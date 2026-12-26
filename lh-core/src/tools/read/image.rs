use std::{io::Cursor, path::Path};

use image::{DynamicImage, ImageFormat as WireImageFormat};

use crate::{
    project_state::{session_output_file, session_output_recorded_path},
    tools::{
        ToolCallContext,
        files::ImageFormat,
        results::{OutputFileId, OutputFileReference, save_spool},
    },
};

const MAX_EDGE: u32 = 2000;
const MAX_BASE64_BYTES: usize = 4_500_000;

pub(crate) struct PreparedImage {
    pub bytes: Vec<u8>,
    pub mime: String,
    pub width: u32,
    pub height: u32,
}

pub(crate) fn prepare(bytes: &[u8], format: ImageFormat) -> Result<PreparedImage, String> {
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

pub(crate) async fn save(
    image: &PreparedImage,
    file_stem: &str,
    workspace_root: &Path,
    session_id: &str,
    context: &ToolCallContext<'_>,
) -> Option<OutputFileReference> {
    let extension = if image.mime == "image/jpeg" {
        "jpg"
    } else {
        "png"
    };
    let file_name = format!("{file_stem}.{extension}");
    save_spool(
        &session_output_file(workspace_root, session_id, &file_name),
        &image.bytes,
        context.output,
        &OutputFileId::new(file_stem).ok()?,
        &session_output_recorded_path(session_id, &file_name),
        context.now,
    )
    .await
    .ok()
}
