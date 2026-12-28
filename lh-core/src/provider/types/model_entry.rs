use super::super::thinking::ThinkingStyle;

const LARGEST_OUTPUT_WINDOW_DIVISOR: u64 = 3;
pub(in crate::provider) const UNKNOWN_OUTPUT_LIMIT: u64 = 64_000;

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
    pub output_limit: Option<u64>,
    pub expects_reasoning_text: bool,
}

impl ModelEntry {
    pub(in crate::provider) fn named(id: String) -> Self {
        Self {
            id,
            display_name: None,
            context_window: None,
            output_limit: None,
            thinking_levels: Vec::new(),
            thinking_style: None,
            input_image: None,
            format: None,
        }
    }

    pub(in crate::provider) fn completed_by(self, other: Self) -> Self {
        Self {
            display_name: self.display_name.or(other.display_name),
            context_window: self.context_window.or(other.context_window),
            output_limit: self.output_limit.or(other.output_limit),
            thinking_style: self.thinking_style.or(other.thinking_style),
            input_image: self.input_image.or(other.input_image),
            format: self.format.or(other.format),
            thinking_levels: if self.thinking_levels.is_empty() {
                other.thinking_levels
            } else {
                self.thinking_levels
            },
            id: self.id,
        }
    }

    fn largest_output_share(&self) -> Option<u64> {
        self.context_window
            .map(|window| window / LARGEST_OUTPUT_WINDOW_DIVISOR)
    }

    pub(crate) fn usable_output_limit(&self) -> Option<u64> {
        let limit = self.output_limit?;
        Some(
            self.largest_output_share()
                .map_or(limit, |share| limit.min(share)),
        )
    }

    pub fn capabilities(&self) -> ModelCapabilities {
        ModelCapabilities {
            thinking_levels: self.thinking_levels.clone(),
            thinking_style: self.thinking_style,
            input_image: self.input_image,
            output_limit: self.usable_output_limit().or_else(|| {
                self.largest_output_share()
                    .map(|share| share.min(UNKNOWN_OUTPUT_LIMIT))
            }),
            expects_reasoning_text: false,
        }
    }
}
