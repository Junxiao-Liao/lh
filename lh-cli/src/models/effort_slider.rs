use lh_core::{ThinkingValue, select_level};

use crate::composer::Editor;

pub const SLIDER_STEP: f64 = 0.05;
pub const SLIDER_COARSE_STEP: f64 = 0.25;

#[derive(Clone, Debug)]
pub struct EffortSlider {
    pub value: f64,
    pub editor: Editor,
    pub model_name: Option<String>,
    pub model_levels: Vec<String>,
    pub dragging: bool,
}

impl EffortSlider {
    pub fn new(current: f64, model_name: Option<String>, model_levels: Vec<String>) -> Self {
        let clamped = clamp_effort(current);
        let mut editor = Editor::new();
        editor.set_text(&format_effort(clamped));
        Self {
            value: clamped,
            editor,
            model_name,
            model_levels,
            dragging: false,
        }
    }

    pub fn set_value(&mut self, value: f64) {
        self.value = clamp_effort(value);
        self.editor.set_text(&format_effort(self.value));
    }

    pub fn step_left(&mut self, coarse: bool) {
        let delta = if coarse {
            SLIDER_COARSE_STEP
        } else {
            SLIDER_STEP
        };
        self.set_value(self.value - delta);
    }

    pub fn step_right(&mut self, coarse: bool) {
        let delta = if coarse {
            SLIDER_COARSE_STEP
        } else {
            SLIDER_STEP
        };
        self.set_value(self.value + delta);
    }

    pub fn set_min(&mut self) {
        self.set_value(0.0);
    }

    pub fn set_max(&mut self) {
        self.set_value(1.0);
    }

    pub fn input_text(&mut self, text: &str) {
        let filtered: String = text
            .chars()
            .filter(|ch| ch.is_ascii_digit() || *ch == '.')
            .collect();
        if filtered.is_empty() {
            return;
        }
        self.editor.insert(&filtered);
        self.sync_from_editor();
    }

    pub fn backspace(&mut self) {
        self.editor.backspace();
        self.sync_from_editor();
    }

    pub fn sync_from_editor(&mut self) {
        let raw = self.editor.text();
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            self.value = 0.0;
            return;
        }
        if let Ok(parsed) = trimmed.parse::<f64>()
            && parsed.is_finite()
        {
            self.value = clamp_effort(parsed);
        }
    }

    pub fn set_from_track_col(&mut self, rel_col: usize, track_width: usize) {
        if track_width <= 1 {
            return;
        }
        let ratio = (rel_col.min(track_width - 1)) as f64 / (track_width - 1) as f64;
        let snapped = (ratio * 20.0).round() / 20.0;
        self.set_value(snapped);
    }

    pub fn value_string(&self) -> String {
        format_effort(self.value)
    }

    pub fn mapped_level(&self) -> Option<&str> {
        let thinking = ThinkingValue::new(self.value)?;
        if thinking.is_off() {
            return Some("off");
        }
        let index = select_level(thinking, &self.model_levels)?;
        self.model_levels.get(index).map(String::as_str)
    }

    pub fn summary_band(&self) -> &'static str {
        if self.value <= 0.001 {
            "off"
        } else if self.value < 0.35 {
            "light"
        } else if self.value < 0.65 {
            "balanced"
        } else if self.value < 0.90 {
            "deep"
        } else {
            "maximum"
        }
    }
}

pub fn clamp_effort(value: f64) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    let clamped = value.clamp(0.0, 1.0);
    (clamped * 100.0).round() / 100.0
}

pub fn format_effort(value: f64) -> String {
    let clamped = clamp_effort(value);
    if (clamped - 0.0).abs() < 0.001 {
        "0".to_owned()
    } else if (clamped - 1.0).abs() < 0.001 {
        "1".to_owned()
    } else {
        let s = format!("{clamped:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}
