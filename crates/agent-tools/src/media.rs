//! Screenshot normalization (downscale + JPEG encode) to control vision token cost.

use std::io::Cursor;

use image::GenericImageView;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;

use crate::ToolError;

pub const DEFAULT_MAX_LONG_EDGE: u32 = 1280;
pub const DEFAULT_JPEG_QUALITY: u8 = 75;

#[derive(Debug, Clone)]
pub struct ProcessedImage {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
    pub ext: &'static str,
    pub width: u32,
    pub height: u32,
}

/// Decodes a PNG/JPEG/WebP screenshot, optionally downscales preserving aspect ratio,
/// and re-encodes as JPEG for compact artifact storage and Anthropic vision payloads.
pub fn process_screenshot(
    input: &[u8],
    max_long_edge: u32,
    jpeg_quality: u8,
) -> Result<ProcessedImage, ToolError> {
    let img = image::load_from_memory(input)?;
    let (orig_w, orig_h) = img.dimensions();
    let long_edge = orig_w.max(orig_h);

    let resized = if max_long_edge > 0 && long_edge > max_long_edge {
        img.resize(max_long_edge, max_long_edge, FilterType::Triangle)
    } else {
        img
    };

    let (width, height) = resized.dimensions();
    let rgb = resized.to_rgb8();
    let mut out = Vec::new();
    let mut encoder =
        JpegEncoder::new_with_quality(Cursor::new(&mut out), jpeg_quality.clamp(10, 95));
    encoder.encode_image(&rgb)?;

    Ok(ProcessedImage {
        bytes: out,
        mime: "image/jpeg",
        ext: "jpg",
        width,
        height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgba, RgbaImage};

    #[test]
    fn downscales_large_png_to_compact_jpeg() {
        let mut canvas = RgbaImage::new(2400, 1080);
        for pixel in canvas.pixels_mut() {
            *pixel = Rgba([32, 96, 180, 255]);
        }
        let mut png_bytes = Vec::new();
        image::DynamicImage::ImageRgba8(canvas)
            .write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
            .unwrap();

        let processed = process_screenshot(&png_bytes, 1280, 75).unwrap();
        assert_eq!(processed.mime, "image/jpeg");
        assert_eq!(processed.width, 1280);
        assert_eq!(processed.height, 576);
        assert!(!processed.bytes.is_empty());
    }
}
