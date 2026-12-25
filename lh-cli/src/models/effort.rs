use lh_core::api::models::{ThinkingValue, select_level};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffortPreset {
    pub name: &'static str,
    pub value: &'static str,
}

pub const EFFORT_PRESETS: &[EffortPreset] = &[
    EffortPreset {
        name: "off",
        value: "0",
    },
    EffortPreset {
        name: "none",
        value: "0",
    },
    EffortPreset {
        name: "minimal",
        value: "0.15",
    },
    EffortPreset {
        name: "low",
        value: "0.25",
    },
    EffortPreset {
        name: "medium",
        value: "0.5",
    },
    EffortPreset {
        name: "high",
        value: "0.75",
    },
    EffortPreset {
        name: "xhigh",
        value: "0.9",
    },
    EffortPreset {
        name: "max",
        value: "1",
    },
];

pub fn parse_effort(raw: &str) -> Option<(String, String)> {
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

pub fn parse_effort_arg(raw: &str) -> Option<(String, String)> {
    parse_effort(raw)
}

fn effort_label(thinking: f64) -> &'static str {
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

pub fn level_to_effort_value(level: &str, levels: &[String]) -> Option<f64> {
    if level.eq_ignore_ascii_case("off") || level.eq_ignore_ascii_case("none") {
        return Some(0.0);
    }
    let index = levels
        .iter()
        .position(|candidate| candidate.eq_ignore_ascii_case(level))?;
    Some(index_to_effort_value(index + 1, levels))
}

pub fn index_to_effort_value(option_index: usize, levels: &[String]) -> f64 {
    if option_index == 0 || levels.is_empty() {
        return 0.0;
    }
    let level_idx = (option_index - 1).min(levels.len() - 1);
    let last = levels.len() - 1;
    if last == 0 {
        return 1.0;
    }
    if level_idx == 0 {
        clamp_effort((0.25 / last as f64).max(0.01))
    } else {
        clamp_effort(level_idx as f64 / last as f64)
    }
}

pub fn effort_name(effort: f64, levels: &[String]) -> Option<String> {
    if levels.is_empty() {
        return None;
    }
    let level = ThinkingValue::new(clamp_effort(effort))
        .and_then(|value| select_level(value, levels))
        .and_then(|index| levels.get(index));
    Some(level.map_or_else(|| "off".to_owned(), Clone::clone))
}

pub fn model_with_effort(model: &str, effort_name: Option<String>) -> String {
    std::iter::once(model.to_owned())
        .chain(effort_name)
        .collect::<Vec<_>>()
        .join(" · ")
}
