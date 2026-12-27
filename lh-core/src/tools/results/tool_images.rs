use std::path::{Path, PathBuf};

use super::{
    output_files::{OutputFileId, OutputFiles},
    tool_result::ToolResult,
};
use crate::{project_state::ProjectStatePaths, session_events::ToolImage};

pub(crate) async fn tool_images(
    result: &ToolResult,
    output_files: &OutputFiles,
    project: &ProjectStatePaths,
    workspace_root: &Path,
) -> Vec<ToolImage> {
    let mut images = Vec::new();
    if let Some(image) = &result.image {
        let id = result.output_file.as_ref().map(|file| &file.output_file_id);
        images.push(ToolImage {
            mime: image.mime.clone(),
            stored_path: stored_path(id, output_files, project).await,
            source_path: Some(workspace_root.join(&result.operation)),
            width: Some(image.width),
            height: Some(image.height),
        });
    }
    for image in &result.images {
        images.push(ToolImage {
            mime: image.mime.clone(),
            stored_path: stored_path(Some(&image.output_file_id), output_files, project).await,
            source_path: None,
            width: None,
            height: None,
        });
    }
    images
}

pub(crate) async fn stored_path(
    id: Option<&OutputFileId>,
    output_files: &OutputFiles,
    project: &ProjectStatePaths,
) -> Option<PathBuf> {
    let record = output_files.output_file(id?).await.ok()??;
    Some(project.resolve_recorded_path(&record.path))
}
