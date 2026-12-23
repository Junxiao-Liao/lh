use std::path::Path;

use crate::{
    provider::ImagePart,
    tools::results::{OutputFiles, ToolResult},
};

pub(super) async fn load_images(
    result: &ToolResult,
    output_files: &OutputFiles,
    workspace_root: &Path,
) -> Vec<ImagePart> {
    let (Some(image), Some(reference)) = (&result.image, &result.output_file) else {
        return Vec::new();
    };
    let Ok(Some(record)) = output_files.output_file(&reference.output_file_id).await else {
        return Vec::new();
    };
    let path = workspace_root.join(&record.path);
    let loaded = tokio::task::spawn_blocking(move || std::fs::read(&path)).await;
    match loaded {
        Ok(Ok(bytes)) => vec![ImagePart {
            mime: image.mime.clone(),
            bytes: std::sync::Arc::from(bytes),
        }],
        _ => Vec::new(),
    }
}
