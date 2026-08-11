use nom_exif::{ExifDateTime, ExifTag};
use rayon::prelude::*;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone)]
pub struct Photo {
    pub path: PathBuf,
    pub timestamp: i64,
    pub orientation: u8,
}

pub fn enumerate(roots: Vec<PathBuf>) -> Result<Vec<PathBuf>, String> {
    let mut paths = Vec::new();
    let mut seen = HashSet::new();

    // Enumerate first so no pixel data or persistent index is created.
    for root in roots {
        if !root.is_dir() {
            continue;
        }
        for entry in walkdir::WalkDir::new(root).follow_links(false) {
            let entry = entry.map_err(|error| error.to_string())?;
            if entry.file_type().is_file()
                && is_supported(entry.path())
                && seen.insert(entry.path().to_owned())
            {
                paths.push(entry.into_path());
            }
        }
    }

    Ok(paths)
}

pub fn read_photos(paths: Vec<PathBuf>) -> Vec<Photo> {
    // EXIF readers seek directly to metadata; file timestamps are cheap fallbacks.
    paths.par_iter().filter_map(read_photo).collect()
}

pub fn sort(photos: &mut [Photo]) {
    photos.sort_unstable_by(|left, right| {
        right
            .timestamp
            .cmp(&left.timestamp)
            .then_with(|| left.path.cmp(&right.path))
    });
}

pub fn is_supported(path: &Path) -> bool {
    let Some(extension) = path.extension().and_then(|value| value.to_str()) else {
        return false;
    };
    extension.eq_ignore_ascii_case("jpg")
        || extension.eq_ignore_ascii_case("jpeg")
        || extension.eq_ignore_ascii_case("heic")
        || extension.eq_ignore_ascii_case("heif")
}

fn read_photo(path: &PathBuf) -> Option<Photo> {
    let metadata = path.metadata().ok()?;
    let fallback = metadata
        .created()
        .or_else(|_| metadata.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH);
    let mut timestamp = system_timestamp(fallback);
    let mut orientation = 1;

    if let Ok(exif) = nom_exif::read_exif(path) {
        if let Some(date) = exif
            .get(ExifTag::DateTimeOriginal)
            .and_then(|value| value.as_datetime())
        {
            timestamp = exif_timestamp(date);
        }
        if let Some(value) = exif
            .get(ExifTag::Orientation)
            .and_then(|value| value.as_u16())
        {
            orientation = value.clamp(1, 8) as u8;
        }
    }

    Some(Photo {
        path: path.clone(),
        timestamp,
        orientation,
    })
}

fn exif_timestamp(value: ExifDateTime) -> i64 {
    match value {
        ExifDateTime::Aware(date) => date.timestamp(),
        ExifDateTime::Naive(date) => date.and_utc().timestamp(),
    }
}

fn system_timestamp(value: SystemTime) -> i64 {
    match value.duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.as_secs() as i64,
        Err(error) => -(error.duration().as_secs() as i64),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_supported_extensions_without_case_sensitivity() {
        //
        // Arrange
        //
        let paths = ["a.jpg", "b.JPEG", "c.heic", "d.HEIF"];

        //
        // Act
        //
        let supported: Vec<_> = paths
            .iter()
            .map(|path| is_supported(Path::new(path)))
            .collect();

        //
        // Assert
        //
        assert_eq!(supported, [true, true, true, true]);
        assert!(!is_supported(Path::new("a.png")));
    }

    #[test]
    fn converts_times_before_the_unix_epoch() {
        //
        // Arrange
        //
        let time = UNIX_EPOCH - std::time::Duration::from_secs(12);

        //
        // Act
        //
        let timestamp = system_timestamp(time);

        //
        // Assert
        //
        assert_eq!(timestamp, -12);
    }
}
