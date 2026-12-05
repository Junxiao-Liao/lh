use agent_client_protocol::{v1, v2};
use lh_core::{ApprovalMode, ModelEntry, ProviderSet};

use super::{
    capabilities::{CONFIG_MODE_ID, CONFIG_MODEL_ID, CONFIG_THOUGHT_LEVEL_ID},
    domain::{ConfigChoice, ConfigOptionCategoryIr, ConfigOptionIr},
};

pub fn available_modes(bundled: bool) -> Vec<ApprovalMode> {
    if bundled {
        vec![
            ApprovalMode::Manual,
            ApprovalMode::AllowEdits,
            ApprovalMode::Auto,
            ApprovalMode::MoreAuto,
            ApprovalMode::Yolo,
        ]
    } else {
        vec![
            ApprovalMode::Manual,
            ApprovalMode::AllowEdits,
            ApprovalMode::Auto,
            ApprovalMode::Yolo,
        ]
    }
}

pub fn parse_mode_id(value: &str, bundled: bool) -> Option<ApprovalMode> {
    let parsed = ApprovalMode::parse(value)?;
    if parsed == ApprovalMode::MoreAuto && !bundled {
        return None;
    }
    Some(parsed)
}

pub fn parse_thought_level_id(value: &str) -> Option<f64> {
    match value.trim().to_ascii_lowercase().as_str() {
        "off" | "none" => Some(0.0),
        "low" => Some(0.25),
        "medium" => Some(0.5),
        "high" => Some(0.75),
        "max" => Some(1.0),
        other => other
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && (0.0..=1.0).contains(v)),
    }
}

pub fn thinking_to_level_id(thinking: f64) -> &'static str {
    if thinking <= 0.05 {
        "off"
    } else if thinking < 0.375 {
        "low"
    } else if thinking < 0.625 {
        "medium"
    } else if thinking < 0.875 {
        "high"
    } else {
        "max"
    }
}

fn thought_level_choices() -> Vec<ConfigChoice> {
    vec![
        ConfigChoice {
            id: "off".to_owned(),
            name: "Off".to_owned(),
            description: Some("Disable extended reasoning / thinking".to_owned()),
        },
        ConfigChoice {
            id: "low".to_owned(),
            name: "Low".to_owned(),
            description: Some("Light reasoning effort (0.25)".to_owned()),
        },
        ConfigChoice {
            id: "medium".to_owned(),
            name: "Medium".to_owned(),
            description: Some("Balanced reasoning effort (0.50)".to_owned()),
        },
        ConfigChoice {
            id: "high".to_owned(),
            name: "High".to_owned(),
            description: Some("Deep reasoning effort (0.75)".to_owned()),
        },
        ConfigChoice {
            id: "max".to_owned(),
            name: "Max".to_owned(),
            description: Some("Maximum reasoning effort (1.00)".to_owned()),
        },
    ]
}

fn mode_label(mode: ApprovalMode) -> &'static str {
    match mode {
        ApprovalMode::Manual => "Manual",
        ApprovalMode::AllowEdits => "Allow Edits",
        ApprovalMode::Auto => "Auto",
        ApprovalMode::MoreAuto => "More Auto",
        ApprovalMode::Yolo => "Yolo",
    }
}

fn mode_description(mode: ApprovalMode) -> &'static str {
    match mode {
        ApprovalMode::Manual => "Prompt before file writes, non-allowlisted commands and egress",
        ApprovalMode::AllowEdits => "Allow workspace edits without prompt; prompt on other actions",
        ApprovalMode::Auto => "Consult grants and reviewer; run reviewed workspace mutations",
        ApprovalMode::MoreAuto => "Run sandboxed commands and workspace writes unreviewed",
        ApprovalMode::Yolo => "Run all actions without approval checks",
    }
}

pub fn build_v1_mode_state(current: ApprovalMode, bundled: bool) -> v1::schema::SessionModeState {
    let resolved = current.resolved_for_variant(bundled);
    let modes = available_modes(bundled)
        .into_iter()
        .map(|mode| {
            v1::schema::SessionMode::new(mode.as_str(), mode_label(mode))
                .description(mode_description(mode))
        })
        .collect();
    v1::schema::SessionModeState::new(resolved.as_str(), modes)
}

pub fn collect_model_choices(
    current_model: &str,
    providers: &ProviderSet,
) -> Vec<(String, String)> {
    let mut seen = Vec::new();
    let mut add = |id: String, name: String| {
        if !seen.iter().any(|(existing, _)| existing == &id) {
            seen.push((id, name));
        }
    };
    if !current_model.is_empty() {
        add(current_model.to_owned(), current_model.to_owned());
    }
    for declaration in providers.declarations() {
        for entry in &declaration.models {
            let reference = format!("{}/{}", declaration.id, entry.id);
            let label = model_display_name(&reference, entry);
            add(reference, label);
        }
    }
    drop(add);
    if seen.is_empty() {
        seen.push(("default".to_owned(), "default".to_owned()));
    }
    seen
}

fn model_display_name(reference: &str, entry: &ModelEntry) -> String {
    match entry.display_name.as_deref() {
        Some(name) if !name.is_empty() && name != reference => {
            format!("{name} ({reference})")
        }
        _ => reference.to_owned(),
    }
}

pub fn build_config_options(
    current_mode: ApprovalMode,
    bundled: bool,
    current_model: &str,
    models: &[(String, String)],
    current_thinking: f64,
) -> Vec<ConfigOptionIr> {
    let resolved_mode = current_mode.resolved_for_variant(bundled);
    let mode_choices: Vec<ConfigChoice> = available_modes(bundled)
        .into_iter()
        .map(|mode| ConfigChoice {
            id: mode.as_str().to_owned(),
            name: mode_label(mode).to_owned(),
            description: Some(mode_description(mode).to_owned()),
        })
        .collect();
    let model_choices: Vec<ConfigChoice> = models
        .iter()
        .map(|(id, name)| ConfigChoice {
            id: id.clone(),
            name: name.clone(),
            description: None,
        })
        .collect();
    let selected_model = if current_model.is_empty() {
        models
            .first()
            .map(|(id, _)| id.as_str())
            .unwrap_or("default")
    } else {
        current_model
    };
    vec![
        ConfigOptionIr {
            id: CONFIG_MODE_ID,
            name: "Permission mode",
            category: ConfigOptionCategoryIr::Mode,
            current_value: resolved_mode.as_str().to_owned(),
            options: mode_choices,
        },
        ConfigOptionIr {
            id: CONFIG_MODEL_ID,
            name: "Model",
            category: ConfigOptionCategoryIr::Model,
            current_value: selected_model.to_owned(),
            options: model_choices,
        },
        ConfigOptionIr {
            id: CONFIG_THOUGHT_LEVEL_ID,
            name: "Reasoning effort",
            category: ConfigOptionCategoryIr::ThoughtLevel,
            current_value: thinking_to_level_id(current_thinking).to_owned(),
            options: thought_level_choices(),
        },
    ]
}

pub fn to_v1_config_options(options: &[ConfigOptionIr]) -> Vec<v1::schema::SessionConfigOption> {
    options
        .iter()
        .map(|option| {
            let choices: Vec<v1::schema::SessionConfigSelectOption> = option
                .options
                .iter()
                .map(|choice| {
                    let mut item = v1::schema::SessionConfigSelectOption::new(
                        choice.id.clone(),
                        choice.name.clone(),
                    );
                    if let Some(desc) = &choice.description {
                        item = item.description(desc.clone());
                    }
                    item
                })
                .collect();
            let category = match option.category {
                ConfigOptionCategoryIr::Mode => v1::schema::SessionConfigOptionCategory::Mode,
                ConfigOptionCategoryIr::Model => v1::schema::SessionConfigOptionCategory::Model,
                ConfigOptionCategoryIr::ThoughtLevel => {
                    v1::schema::SessionConfigOptionCategory::ThoughtLevel
                }
            };
            v1::schema::SessionConfigOption::select(
                option.id,
                option.name,
                option.current_value.clone(),
                choices,
            )
            .category(category)
        })
        .collect()
}

pub fn to_v2_config_options(options: &[ConfigOptionIr]) -> Vec<v2::schema::SessionConfigOption> {
    options
        .iter()
        .map(|option| {
            let choices: Vec<v2::schema::SessionConfigSelectOption> = option
                .options
                .iter()
                .map(|choice| {
                    let mut item = v2::schema::SessionConfigSelectOption::new(
                        choice.id.clone(),
                        choice.name.clone(),
                    );
                    if let Some(desc) = &choice.description {
                        item = item.description(desc.clone());
                    }
                    item
                })
                .collect();
            let category = match option.category {
                ConfigOptionCategoryIr::Mode => v2::schema::SessionConfigOptionCategory::Mode,
                ConfigOptionCategoryIr::Model => v2::schema::SessionConfigOptionCategory::Model,
                ConfigOptionCategoryIr::ThoughtLevel => {
                    v2::schema::SessionConfigOptionCategory::ThoughtLevel
                }
            };
            v2::schema::SessionConfigOption::select(
                option.id,
                option.name,
                option.current_value.clone(),
                choices,
            )
            .category(category)
        })
        .collect()
}
