use crate::{
    project_state::ProjectStatePaths,
    prompts::prompt_text,
    provider::ImagePart,
    tools::results::{OutputFiles, ToolResult},
};

const MISSING_IMAGE: &str = include_str!("../../prompts/sections/missing_image.md");

pub(super) async fn with_stored_image(
    text: String,
    result: &ToolResult,
    output_files: &OutputFiles,
    project: &ProjectStatePaths,
) -> (String, Vec<ImagePart>) {
    let Some(image) = &result.image else {
        return (text, Vec::new());
    };
    match read_stored_image(result, output_files, project).await {
        Some(bytes) => {
            let part = ImagePart {
                mime: image.mime.clone(),
                bytes: std::sync::Arc::from(bytes),
            };
            (text, vec![part])
        }
        None => (
            format!("{text}\n{}", prompt_text(MISSING_IMAGE)),
            Vec::new(),
        ),
    }
}

async fn read_stored_image(
    result: &ToolResult,
    output_files: &OutputFiles,
    project: &ProjectStatePaths,
) -> Option<Vec<u8>> {
    let reference = result.output_file.as_ref()?;
    let record = output_files
        .output_file(&reference.output_file_id)
        .await
        .ok()??;
    let path = project.resolve_recorded_path(&record.path);
    tokio::task::spawn_blocking(move || std::fs::read(&path))
        .await
        .ok()?
        .ok()
}
