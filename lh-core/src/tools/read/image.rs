use std::io::Cursor;

use image::{DynamicImage, ImageFormat as WireImageFormat};

use crate::tools::files::ImageFormat;

const MAX_EDGE: u32 = 2000;
const MAX_BASE64_BYTES: usize = 4_500_000;

pub struct PreparedImage {
    pub bytes: Vec<u8>,
    pub mime: String,
    pub width: u32,
    pub height: u32,
}

/// Decodes an image, shrinks it into the provider budget and re-encodes it:
/// JPEG stays JPEG, every other supported format becomes PNG.
pub fn prepare(bytes: &[u8], format: ImageFormat) -> Result<PreparedImage, String> {
    let wire_format = match format {
        ImageFormat::Png => WireImageFormat::Png,
        ImageFormat::Jpeg => WireImageFormat::Jpeg,
        ImageFormat::Gif => WireImageFormat::Gif,
        ImageFormat::WebP => WireImageFormat::WebP,
        ImageFormat::Bmp => WireImageFormat::Bmp,
    };
    let mut image = image::load_from_memory_with_format(bytes, wire_format)
        .map_err(|error| error.to_string())?;
    shrink_to_edge(&mut image, MAX_EDGE);
    loop {
        let encoded = encode(&image, format)?;
        let base64_bytes = encoded.len().div_ceil(3) * 4;
        if base64_bytes <= MAX_BASE64_BYTES || image.width().max(image.height()) <= 16 {
            return Ok(PreparedImage {
                mime: output_mime(format).to_owned(),
                width: image.width(),
                height: image.height(),
                bytes: encoded,
            });
        }
        let width = (image.width() as f64 * 0.75).max(1.0) as u32;
        let height = (image.height() as f64 * 0.75).max(1.0) as u32;
        image = image.resize_exact(width, height, image::imageops::FilterType::Lanczos3);
    }
}

fn shrink_to_edge(image: &mut DynamicImage, edge: u32) {
    let longest = image.width().max(image.height());
    if longest > edge {
        let scale = edge as f64 / longest as f64;
        let width = (image.width() as f64 * scale).max(1.0) as u32;
        let height = (image.height() as f64 * scale).max(1.0) as u32;
        *image = image.resize_exact(width, height, image::imageops::FilterType::Lanczos3);
    }
}

fn encode(image: &DynamicImage, format: ImageFormat) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let output = output_format(format);
    image
        .write_to(&mut Cursor::new(&mut bytes), output)
        .map_err(|error| error.to_string())?;
    Ok(bytes)
}

fn output_format(format: ImageFormat) -> WireImageFormat {
    match format {
        ImageFormat::Jpeg => WireImageFormat::Jpeg,
        _ => WireImageFormat::Png,
    }
}

fn output_mime(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Jpeg => "image/jpeg",
        _ => "image/png",
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn png_bytes(width: u32, height: u32) -> Vec<u8> {
        let image = DynamicImage::new_rgb8(width, height);
        let mut bytes = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut bytes), WireImageFormat::Png)
            .unwrap();
        bytes
    }

    #[test]
    fn a_small_png_round_trips_with_its_dimensions() {
        let prepared = prepare(&png_bytes(8, 6), ImageFormat::Png).unwrap();
        assert_eq!(prepared.mime, "image/png");
        assert_eq!((prepared.width, prepared.height), (8, 6));
        assert!(!prepared.bytes.is_empty());
    }

    #[test]
    fn an_oversized_image_shrinks_into_the_edge_budget() {
        let prepared = prepare(&png_bytes(4000, 2000), ImageFormat::Png).unwrap();
        assert!(prepared.width <= MAX_EDGE);
        assert!(prepared.height <= MAX_EDGE);
        assert_eq!(prepared.width, 2000);
        assert_eq!(prepared.height, 1000);
    }

    #[test]
    fn undecodable_bytes_fail_with_a_reason() {
        assert!(prepare(b"not an image", ImageFormat::Png).is_err());
    }
}
