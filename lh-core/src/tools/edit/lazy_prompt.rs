use crate::prompts::{prompt_text, render_template};
use crate::provider::{ModelMessage, ModelRequest, RetryPatience};

const APPLY_SYSTEM: &str = include_str!("../../../prompts/edit/lazy_apply_system.md");
const APPLY_USER: &str = include_str!("../../../prompts/edit/lazy_apply_user.md");

pub(super) fn request(
    model: &str,
    path: &str,
    original: &str,
    skeleton: &str,
    thinking: f64,
) -> ModelRequest {
    ModelRequest {
        model: model.to_owned(),
        system: vec![prompt_text(APPLY_SYSTEM).to_owned()],
        messages: vec![ModelMessage::User {
            text: render_template(
                prompt_text(APPLY_USER),
                &[
                    ("path", path),
                    ("original", original),
                    ("skeleton", skeleton),
                ],
            ),
        }],
        tools: Vec::new(),
        thinking,
        patience: RetryPatience::Brief,
        ..Default::default()
    }
}
