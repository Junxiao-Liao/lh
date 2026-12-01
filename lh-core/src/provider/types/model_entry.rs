use super::super::thinking::ThinkingStyle;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelEntry {
    pub id: String,
    pub display_name: Option<String>,
    pub context_window: Option<u64>,
    pub output_limit: Option<u64>,
    pub thinking_levels: Vec<String>,
    pub thinking_style: Option<ThinkingStyle>,
    pub input_image: Option<bool>,
    pub format: Option<String>,
}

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
