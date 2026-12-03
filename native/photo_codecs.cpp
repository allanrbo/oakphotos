#include <algorithm>
#include <cstdlib>
#include <cstring>

#include <libheif/heif.h>
#include <libheif/heif_security.h>
#include <turbojpeg.h>

static constexpr int max_pixels = 64'000'000;

extern "C" {

struct PhotoPixels {
    unsigned char* data;
    int width;
    int height;
    int stride;
};

static int copy_heif_pixels(const heif_image* image, PhotoPixels* output) {
    size_t stride = 0;
    const unsigned char* source = heif_image_get_plane_readonly2(
        image, heif_channel_interleaved, &stride);
    int width = heif_image_get_width(image, heif_channel_interleaved);
    int height = heif_image_get_height(image, heif_channel_interleaved);
    if (source == nullptr || width <= 0 || height <= 0 ||
        width > max_pixels / height || stride < static_cast<size_t>(width) * 4) {
        return 0;
    }
    size_t output_size = static_cast<size_t>(width) * height * 4;

    output->data = static_cast<unsigned char*>(std::malloc(output_size));
    if (output->data == nullptr) {
        return 0;
    }

    for (int row = 0; row < height; ++row) {
        std::memcpy(output->data + static_cast<size_t>(row) * width * 4,
                    source + static_cast<size_t>(row) * stride,
                    static_cast<size_t>(width) * 4);
    }
    output->width = width;
    output->height = height;
    output->stride = width * 4;
    return 1;
}

int photo_decode_jpeg(const unsigned char* input, size_t input_size,
                      int target_width, int target_height, PhotoPixels* output) {
    tjhandle decoder = tjInitDecompress();
    if (decoder == nullptr) {
        return 0;
    }

    int width = 0;
    int height = 0;
    int subsampling = 0;
    int colorspace = 0;
    if (tj3Set(decoder, TJPARAM_MAXMEMORY, 256) != 0 ||
        tjDecompressHeader3(decoder, input, input_size, &width, &height,
                            &subsampling, &colorspace) != 0 ||
        width <= 0 || height <= 0 || width > max_pixels / height) {
        tjDestroy(decoder);
        return 0;
    }

    double scale = std::min(1.0, std::min(
        static_cast<double>(target_width) / width,
        static_cast<double>(target_height) / height));
    int needed_width = static_cast<int>(width * scale + 0.999999);
    int needed_height = static_cast<int>(height * scale + 0.999999);

    int factor_count = 0;
    tjscalingfactor* factors = tjGetScalingFactors(&factor_count);
    int scaled_width = width;
    int scaled_height = height;
    for (int index = factor_count - 1; index >= 0; --index) {
        int candidate_width = TJSCALED(width, factors[index]);
        int candidate_height = TJSCALED(height, factors[index]);
        if (candidate_width >= needed_width && candidate_height >= needed_height &&
            candidate_width <= scaled_width && candidate_height <= scaled_height) {
            scaled_width = candidate_width;
            scaled_height = candidate_height;
        }
    }

    size_t output_size = static_cast<size_t>(scaled_width) * scaled_height * 4;
    output->data = static_cast<unsigned char*>(std::malloc(output_size));
    if (output->data == nullptr) {
        tjDestroy(decoder);
        return 0;
    }

    int result = tjDecompress2(decoder, input, input_size, output->data,
                               scaled_width, scaled_width * 4, scaled_height,
                               TJPF_RGBA, 0);
    tjDestroy(decoder);
    if (result != 0) {
        std::free(output->data);
        output->data = nullptr;
        return 0;
    }

    output->width = scaled_width;
    output->height = scaled_height;
    output->stride = scaled_width * 4;
    return 1;
}

int photo_decode_heif(const unsigned char* input, size_t input_size,
                      int target_width, int target_height, PhotoPixels* output) {
    heif_context* context = heif_context_alloc();
    if (context == nullptr) {
        return 0;
    }

    auto* limits = heif_context_get_security_limits(context);
    limits->max_image_size_pixels = max_pixels;
    limits->max_total_memory = 512ULL * 1024 * 1024;
    heif_error error = heif_context_read_from_memory_without_copy(
        context, input, input_size, nullptr);
    if (error.code != heif_error_Ok) {
        heif_context_free(context);
        return 0;
    }

    heif_image_handle* handle = nullptr;
    error = heif_context_get_primary_image_handle(context, &handle);
    if (error.code != heif_error_Ok) {
        heif_context_free(context);
        return 0;
    }

    heif_image_handle* decode_handle = handle;
    int primary_width = heif_image_handle_get_width(handle);
    int primary_height = heif_image_handle_get_height(handle);
    if (primary_width <= 0 || primary_height <= 0 || primary_width > max_pixels / primary_height) {
        heif_image_handle_release(handle);
        heif_context_free(context);
        return 0;
    }
    double scale = std::min(1.0, std::min(
        static_cast<double>(target_width) / primary_width,
        static_cast<double>(target_height) / primary_height));
    int needed_width = static_cast<int>(primary_width * scale + 0.999999);
    int needed_height = static_cast<int>(primary_height * scale + 0.999999);
    heif_item_id thumbnail_ids[16];
    int thumbnail_count = heif_image_handle_get_list_of_thumbnail_IDs(
        handle, thumbnail_ids, 16);
    int64_t best_area = static_cast<int64_t>(primary_width) * primary_height;
    for (int index = 0; index < thumbnail_count; ++index) {
        heif_image_handle* thumbnail = nullptr;
        error = heif_image_handle_get_thumbnail(handle, thumbnail_ids[index], &thumbnail);
        if (error.code != heif_error_Ok) {
            continue;
        }

        int width = heif_image_handle_get_width(thumbnail);
        int height = heif_image_handle_get_height(thumbnail);
        int64_t area = static_cast<int64_t>(width) * height;
        if (width >= needed_width && height >= needed_height && area < best_area) {
            if (decode_handle != handle) {
                heif_image_handle_release(decode_handle);
            }
            decode_handle = thumbnail;
            best_area = area;
        } else {
            heif_image_handle_release(thumbnail);
        }
    }

    heif_image* image = nullptr;
    error = heif_decode_image(decode_handle, &image, heif_colorspace_RGB,
                              heif_chroma_interleaved_RGBA, nullptr);
    if (error.code != heif_error_Ok) {
        if (decode_handle != handle) {
            heif_image_handle_release(decode_handle);
        }
        heif_image_handle_release(handle);
        heif_context_free(context);
        return 0;
    }

    int result = copy_heif_pixels(image, output);
    heif_image_release(image);
    if (decode_handle != handle) {
        heif_image_handle_release(decode_handle);
    }
    heif_image_handle_release(handle);
    heif_context_free(context);
    return result;
}

void photo_pixels_free(unsigned char* pixels) {
    std::free(pixels);
}

}
