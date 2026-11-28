use lh_core::WriteScope;

use super::{
    effort_slider::{EffortSlider, format_effort},
    picker::PickerContinuation,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffortPreset {
    pub name: &'static str,
    pub value: &'static str,
}

pub const EFFORT_PRESETS: &[EffortPreset] = &[
    EffortPreset { name: "off", value: "0" },
    EffortPreset { name: "none", value: "0" },
    EffortPreset { name: "minimal", value: "0.15" },
    EffortPreset { name: "low", value: "0.25" },
    EffortPreset { name: "medium", value: "0.5" },
    EffortPreset { name: "high", value: "0.75" },
    EffortPreset { name: "xhigh", value: "0.9" },
    EffortPreset { name: "max", value: "1" },
];

pub struct EffortPicker {
    pub key: String,
    pub slider: EffortSlider,
    pub scope: WriteScope,
    pub continuation: PickerContinuation,
}

impl EffortPicker {
    pub fn new(
        key: String,
        current: f64,
        model_name: Option<String>,
        model_levels: Vec<String>,
        scope: WriteScope,
        continuation: PickerContinuation,
    ) -> Self {
        Self {
            key,
            slider: EffortSlider::new(current, model_name, model_levels),
            scope,
            continuation,
        }
    }

    pub fn title(&self) -> &'static str {
        if self.key == "approval.reviewer.effort" {
            "reviewer reasoning effort"
        } else {
            "reasoning effort"
        }
    }

    pub fn toggle_scope(&mut self) {
        self.scope = match self.scope {
            WriteScope::Project => WriteScope::Global,
            WriteScope::Global => WriteScope::Project,
        };
    }

    pub fn selected_value(&self) -> (String, String) {
        let value = self.slider.value_string();
        let label = self
            .slider
            .mapped_level()
            .unwrap_or_else(|| self.slider.summary_band())
            .to_owned();
        (label, value)
    }
}

pub fn parse_effort_arg(raw: &str) -> Option<(String, String)> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if let Some(preset) = EFFORT_PRESETS.iter().find(|preset| preset.name == trimmed) {
        return Some((preset.name.to_owned(), preset.value.to_owned()));
    }
    let parsed = trimmed.parse::<f64>().ok()?;
    if parsed.is_finite() && (0.0..=1.0).contains(&parsed) {
        let formatted = format_effort(parsed);
        return Some((effort_label(parsed).to_owned(), formatted));
    }
    None
}

pub fn effort_label(thinking: f64) -> &'static str {
    if thinking <= 0.001 {
        "off"
    } else if thinking < 0.35 {
        "low"
    } else if thinking < 0.65 {
        "medium"
    } else if thinking < 0.90 {
        "high"
    } else {
        "max"
    }
}
