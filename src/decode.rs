use fast_image_resize::images::Image;
use fast_image_resize::{PixelType, ResizeAlg, ResizeOptions, Resizer};
use std::ffi::c_int;
use std::io::Read;
use std::path::Path;
use std::sync::LazyLock;

pub const MAX_INPUT_BYTES: u64 = 128 * 1024 * 1024;

#[repr(C)]
struct PhotoPixels {
    data: *mut u8,
    width: c_int,
    height: c_int,
    stride: c_int,
}

unsafe extern "C" {
    fn photo_decode_jpeg(
        input: *const u8,
        input_size: usize,
        target_width: c_int,
        target_height: c_int,
        output: *mut PhotoPixels,
    ) -> c_int;
    fn photo_decode_heif(
        input: *const u8,
        input_size: usize,
        target_width: c_int,
        target_height: c_int,
        output: *mut PhotoPixels,
    ) -> c_int;
    fn photo_pixels_free(pixels: *mut u8);
}

#[derive(Debug, Clone)]
pub struct DecodedPhoto {
    pub pixels: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

pub fn decode(
    path: &Path,
    orientation: u8,
    target_width: u32,
    target_height: u32,
) -> Result<DecodedPhoto, String> {
    // Bound the read even if the file grows after the metadata check.
    let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let size = file.metadata().map_err(|error| error.to_string())?.len();
    let oversized = || format!("{} exceeds the 128 MiB input limit", path.display());
    if size > MAX_INPUT_BYTES {
        return Err(oversized());
    }
    let mut input = Vec::with_capacity(size as usize);
    file.take(MAX_INPUT_BYTES + 1)
        .read_to_end(&mut input)
        .map_err(|error| error.to_string())?;
    if input.len() as u64 > MAX_INPUT_BYTES {
        return Err(oversized());
    }
    let mut output = PhotoPixels {
        data: std::ptr::null_mut(),
        width: 0,
        height: 0,
        stride: 0,
    };

    let is_heif = path
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| {
            value.eq_ignore_ascii_case("heic") || value.eq_ignore_ascii_case("heif")
        });
    let success = unsafe {
        if is_heif {
            photo_decode_heif(
                input.as_ptr(),
                input.len(),
                target_width as c_int,
                target_height as c_int,
                &mut output,
            )
        } else {
            photo_decode_jpeg(
                input.as_ptr(),
                input.len(),
                target_width as c_int,
                target_height as c_int,
                &mut output,
            )
        }
    };
    drop(input);
    if success == 0 || output.data.is_null() || output.width <= 0 || output.height <= 0 {
        return Err(format!("could not decode {}", path.display()));
    }

    // Copy out of the native allocation immediately so Rust owns the pixels.
    let size = output.width as usize * output.height as usize * 4;
    let pixels = unsafe { std::slice::from_raw_parts(output.data, size).to_vec() };
    unsafe { photo_pixels_free(output.data) };
    let decoded = DecodedPhoto {
        pixels,
        width: output.width as u32,
        height: output.height as u32,
    };
    let decoded = if is_heif {
        decoded
    } else {
        orient(decoded, orientation)
    };
    resize(decoded, target_width, target_height)
}

fn resize(
    decoded: DecodedPhoto,
    target_width: u32,
    target_height: u32,
) -> Result<DecodedPhoto, String> {
    let (width, height) = fit_size(decoded.width, decoded.height, target_width, target_height);
    if width == decoded.width && height == decoded.height {
        return Ok(decoded);
    }

    // Use 16-bit linear light so dark tones retain precision during Lanczos3.
    let source = Image::from_vec_u8(
        decoded.width,
        decoded.height,
        decoded.pixels,
        PixelType::U8x4,
    )
    .map_err(|error| error.to_string())?;
    static MAPPER: LazyLock<fast_image_resize::PixelComponentMapper> =
        LazyLock::new(fast_image_resize::create_srgb_mapper);
    let mut linear_source = Image::new(decoded.width, decoded.height, PixelType::U16x4);
    MAPPER
        .forward_map(&source, &mut linear_source)
        .map_err(|error| error.to_string())?;
    drop(source);

    let mut linear_destination = Image::new(width, height, PixelType::U16x4);
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(
        fast_image_resize::FilterType::Lanczos3,
    ));
    Resizer::new()
        .resize(&linear_source, &mut linear_destination, &options)
        .map_err(|error| error.to_string())?;
    drop(linear_source);
    let mut destination = Image::new(width, height, PixelType::U8x4);
    MAPPER
        .backward_map(&linear_destination, &mut destination)
        .map_err(|error| error.to_string())?;

    Ok(DecodedPhoto {
        pixels: destination.into_vec(),
        width,
        height,
    })
}

pub fn fit_size(width: u32, height: u32, max_width: u32, max_height: u32) -> (u32, u32) {
    let scale = (max_width as f64 / width as f64)
        .min(max_height as f64 / height as f64)
        .min(1.0);
    (
        (width as f64 * scale).round().max(1.0) as u32,
        (height as f64 * scale).round().max(1.0) as u32,
    )
}

fn orient(decoded: DecodedPhoto, orientation: u8) -> DecodedPhoto {
    if orientation == 1 {
        return decoded;
    }

    let swaps_dimensions = (5..=8).contains(&orientation);
    let output_width = if swaps_dimensions {
        decoded.height
    } else {
        decoded.width
    };
    let output_height = if swaps_dimensions {
        decoded.width
    } else {
        decoded.height
    };
    let mut pixels = vec![0; decoded.pixels.len()];

    for y in 0..decoded.height {
        for x in 0..decoded.width {
            let (output_x, output_y) = match orientation {
                2 => (decoded.width - 1 - x, y),
                3 => (decoded.width - 1 - x, decoded.height - 1 - y),
                4 => (x, decoded.height - 1 - y),
                5 => (y, x),
                6 => (decoded.height - 1 - y, x),
                7 => (decoded.height - 1 - y, decoded.width - 1 - x),
                8 => (y, decoded.width - 1 - x),
                _ => (x, y),
            };
            let source = ((y * decoded.width + x) * 4) as usize;
            let destination = ((output_y * output_width + output_x) * 4) as usize;
            pixels[destination..destination + 4]
                .copy_from_slice(&decoded.pixels[source..source + 4]);
        }
    }

    DecodedPhoto {
        pixels,
        width: output_width,
        height: output_height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_oversized_files_before_decoding() {
        //
        // Arrange
        //
        let file = tempfile::NamedTempFile::new().unwrap();
        file.as_file().set_len(128 * 1024 * 1024 + 1).unwrap();

        //
        // Act
        //
        let error = decode(file.path(), 1, 100, 100).unwrap_err();

        //
        // Assert
        //
        assert!(error.contains("exceeds the 128 MiB input limit"));
    }

    #[test]
    fn fits_without_upscaling() {
        //
        // Arrange
        //
        let source = (4000, 3000);

        //
        // Act
        //
        let thumbnail = fit_size(source.0, source.1, 800, 800);
        let unchanged = fit_size(source.0, source.1, 8000, 8000);

        //
        // Assert
        //
        assert_eq!(thumbnail, (800, 600));
        assert_eq!(unchanged, source);
    }

    #[test]
    fn rotates_clockwise() {
        //
        // Arrange
        //
        let photo = DecodedPhoto {
            pixels: vec![1, 0, 0, 255, 2, 0, 0, 255],
            width: 2,
            height: 1,
        };

        //
        // Act
        //
        let rotated = orient(photo, 6);

        //
        // Assert
        //
        assert_eq!((rotated.width, rotated.height), (1, 2));
        assert_eq!(rotated.pixels, vec![1, 0, 0, 255, 2, 0, 0, 255]);
    }
}
