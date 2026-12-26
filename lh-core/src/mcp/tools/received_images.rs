use base64::{Engine as _, engine::general_purpose::STANDARD};
use rust_i18n::t;
use serde_json::Value as Json;

use crate::{
    mcp::{
        protocol::images_of_result,
        strings::{IMAGE_FORMAT_UNKNOWN, IMAGE_NOT_SHOWN, IMAGE_NOT_STORED},
    },
    tools::{
        ToolCallContext,
        files::image_format,
        read::image::{self, PreparedImage},
        results::StoredImage,
    },
};

use super::McpToolSetup;

#[derive(Default)]
pub(super) struct ReceivedImages {
    pub(super) stored: Vec<StoredImage>,
    pub(super) problems: Vec<String>,
}

impl ReceivedImages {
    pub(super) async fn store(
        result: &Json,
        setup: &McpToolSetup,
        context: &ToolCallContext<'_>,
    ) -> Self {
        let mut received = Self::default();
        for (number, base64) in (1..).zip(images_of_result(result)) {
            match store_image(number, base64, setup, context).await {
                Ok(image) => received.stored.push(image),
                Err(detail) => received
                    .problems
                    .push(t!(IMAGE_NOT_SHOWN, number = number, detail = detail).to_string()),
            }
        }
        received
    }
}

async fn store_image(
    number: usize,
    base64: &str,
    setup: &McpToolSetup,
    context: &ToolCallContext<'_>,
) -> Result<StoredImage, String> {
    let bytes = STANDARD.decode(base64).map_err(|error| error.to_string())?;
    let prepared = tokio::task::spawn_blocking(move || prepare(&bytes))
        .await
        .map_err(|error| error.to_string())??;
    let file_stem = format!("mcp-image-{}-{number}", context.call_entry.0);
    let (workspace_root, session_id) = (&setup.workspace_root, &setup.session_id);
    let file = image::save(&prepared, &file_stem, workspace_root, session_id, context)
        .await
        .ok_or_else(|| t!(IMAGE_NOT_STORED).to_string())?;
    Ok(StoredImage {
        mime: prepared.mime,
        output_file_id: file.output_file_id,
    })
}

fn prepare(bytes: &[u8]) -> Result<PreparedImage, String> {
    let format = image_format(bytes).ok_or_else(|| t!(IMAGE_FORMAT_UNKNOWN).to_string())?;
    image::prepare(bytes, format)
}
