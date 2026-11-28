use rust_i18n::t;

use crate::provider::{ModelMessage, ModelRequest};

use super::strings::{EDIT_APPLY_SYSTEM, EDIT_APPLY_USER};

pub fn request(
    model: &str,
    path: &str,
    original: &str,
    skeleton: &str,
    thinking: f64,
) -> ModelRequest {
    ModelRequest {
        model: model.to_owned(),
        system: vec![t!(EDIT_APPLY_SYSTEM).to_string()],
        messages: vec![ModelMessage::User {
            text: t!(
                EDIT_APPLY_USER,
                path = path,
                original = original,
                skeleton = skeleton
            )
            .to_string(),
        }],
        tools: Vec::new(),
        thinking,
        ..Default::default()
    }
}
