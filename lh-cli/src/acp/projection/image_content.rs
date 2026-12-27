use base64::{Engine as _, engine::general_purpose::STANDARD};
use lh_core::api::tools::ToolImage;
use rust_i18n::t;
use serde_json::{Map, Value};

use crate::acp::strings::IMAGES_OMITTED;

const MOST_IMAGES: usize = 4;
const MOST_BYTES: usize = 8 * 1024 * 1024;

pub(super) struct ImageContent {
    pub(super) data: String,
    pub(super) mime: String,
    pub(super) uri: Option<String>,
    pub(super) size: Option<Map<String, Value>>,
}

pub(super) struct ShownImages {
    pub(super) images: Vec<ImageContent>,
    pub(super) omitted: usize,
}

pub(super) fn shown_images(images: &[ToolImage]) -> ShownImages {
    let mut bytes_left = MOST_BYTES;
    let shown = images
        .iter()
        .filter_map(|image| {
            let content = image_content(image, bytes_left)?;
            bytes_left -= content.0;
            Some(content.1)
        })
        .take(MOST_IMAGES)
        .collect::<Vec<_>>();
    ShownImages {
        omitted: images.len() - shown.len(),
        images: shown,
    }
}

pub(super) fn omitted_images_note(omitted: usize) -> Option<String> {
    (omitted > 0).then(|| t!(IMAGES_OMITTED, count = omitted).to_string())
}

fn image_content(image: &ToolImage, bytes_left: usize) -> Option<(usize, ImageContent)> {
    let path = image.stored_path.as_ref()?;
    let size = usize::try_from(std::fs::metadata(path).ok()?.len()).ok()?;
    if size > bytes_left {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let content = ImageContent {
        data: STANDARD.encode(&bytes),
        mime: image.mime.clone(),
        uri: image.source_uri(),
        size: image.width.zip(image.height).map(|(width, height)| {
            Map::from_iter([
                ("width".to_owned(), Value::from(width)),
                ("height".to_owned(), Value::from(height)),
            ])
        }),
    };
    Some((size, content))
}
