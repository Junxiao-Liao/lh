use super::super::thinking::ThinkingStyle;

/// One model in a provider's catalog. Metadata is best-effort: a provider that
/// publishes no limits leaves them unknown rather than guessed. Thinking levels
/// are ordered wire tokens; the style says how the format applies them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelEntry {
    pub id: String,
    pub display_name: Option<String>,
    pub context_window: Option<u64>,
    pub output_limit: Option<u64>,
    pub thinking_levels: Vec<String>,
    pub thinking_style: Option<ThinkingStyle>,
    pub input_image: Option<bool>,
}

/// The thinking capability a format needs to translate one request, resolved
/// from the model's catalog entry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelCapabilities {
    pub thinking_levels: Vec<String>,
    pub thinking_style: Option<ThinkingStyle>,
    pub input_image: Option<bool>,
}

impl ModelEntry {
    pub fn capabilities(&self) -> ModelCapabilities {
        ModelCapabilities {
            thinking_levels: self.thinking_levels.clone(),
            thinking_style: self.thinking_style,
            input_image: self.input_image,
        }
    }
}
