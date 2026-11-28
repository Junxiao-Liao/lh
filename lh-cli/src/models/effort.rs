use crate::selection::Selection;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffortPreset {
    pub name: &'static str,
    pub value: &'static str,
    pub label: &'static str,
}

pub const EFFORT_PRESETS: &[EffortPreset] = &[
    EffortPreset {
        name: "off",
        value: "0",
        label: "off (0) - disable extended thinking",
    },
    EffortPreset {
        name: "low",
        value: "0.25",
        label: "low (0.25) - light reasoning",
    },
    EffortPreset {
        name: "medium",
        value: "0.5",
        label: "medium (0.5) - balanced reasoning",
    },
    EffortPreset {
        name: "high",
        value: "0.75",
        label: "high (0.75) - deep reasoning",
    },
    EffortPreset {
        name: "max",
        value: "1",
        label: "max (1.0) - maximum reasoning",
    },
];

pub struct EffortPicker {
    pub selection: Selection,
}

impl EffortPicker {
    pub fn new(current: f64) -> Self {
        let labels = EFFORT_PRESETS
            .iter()
            .map(|preset| preset.label.to_owned())
            .collect();
        let mut selection = Selection::new(labels);
        let closest = EFFORT_PRESETS
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                let da = a.value.parse::<f64>().unwrap_or(0.0) - current;
                let db = b.value.parse::<f64>().unwrap_or(0.0) - current;
                da.abs().total_cmp(&db.abs())
            })
            .map(|(index, _)| index)
            .unwrap_or(0);
        for _ in 0..closest {
            selection.move_down();
        }
        Self { selection }
    }

    pub fn move_up(&mut self) {
        self.selection.move_up();
    }

    pub fn move_down(&mut self) {
        self.selection.move_down();
    }

    pub fn selected_value(&self) -> Option<(&'static str, &'static str)> {
        self.selection
            .selected_index()
            .and_then(|index| EFFORT_PRESETS.get(index))
            .map(|preset| (preset.name, preset.value))
    }
}

pub fn parse_effort_arg(raw: &str) -> Option<(String, String)> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if let Some(preset) = EFFORT_PRESETS.iter().find(|preset| preset.name == trimmed) {
        return Some((preset.name.to_owned(), preset.value.to_owned()));
    }
    let parsed = trimmed.parse::<f64>().ok()?;
    if parsed.is_finite() && (0.0..=1.0).contains(&parsed) {
        return Some((trimmed.clone(), trimmed));
    }
    None
}

pub fn effort_label(thinking: f64) -> &'static str {
    EFFORT_PRESETS
        .iter()
        .min_by(|a, b| {
            let da = a.value.parse::<f64>().unwrap_or(0.0) - thinking;
            let db = b.value.parse::<f64>().unwrap_or(0.0) - thinking;
            da.abs().total_cmp(&db.abs())
        })
        .map(|preset| preset.name)
        .unwrap_or("medium")
}
