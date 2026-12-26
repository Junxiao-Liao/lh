use crate::{
    project_state::ProjectStatePaths,
    prompts::prompt_text,
    provider::ImagePart,
    tools::results::{OutputFileId, OutputFiles, ToolResult},
};

const MISSING_IMAGE: &str = include_str!("../../prompts/sections/missing_image.md");

pub(super) async fn with_stored_images(
    mut text: String,
    result: &ToolResult,
    output_files: &OutputFiles,
    project: &ProjectStatePaths,
) -> (String, Vec<ImagePart>) {
    let read_image = result.image.iter().map(|image| {
        let file = result.output_file.as_ref();
        (&image.mime, file.map(|file| &file.output_file_id))
    });
    let received_images = result
        .images
        .iter()
        .map(|image| (&image.mime, Some(&image.output_file_id)));
    let mut parts = Vec::new();
    for (mime, output_file_id) in read_image.chain(received_images) {
        match read_stored_image(output_file_id, output_files, project).await {
            Some(bytes) => parts.push(ImagePart {
                mime: mime.clone(),
                bytes: std::sync::Arc::from(bytes),
            }),
            None => text = format!("{text}\n{}", prompt_text(MISSING_IMAGE)),
        }
    }
    (text, parts)
}

async fn read_stored_image(
    output_file_id: Option<&OutputFileId>,
    output_files: &OutputFiles,
    project: &ProjectStatePaths,
) -> Option<Vec<u8>> {
    let record = output_files.output_file(output_file_id?).await.ok()??;
    let path = project.resolve_recorded_path(&record.path);
    tokio::task::spawn_blocking(move || std::fs::read(&path))
        .await
        .ok()?
        .ok()
}
