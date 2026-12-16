use agent_client_protocol::{v1, v2};
use lh_core::{ApprovalMode, ModelEntry, ThinkingValue, select_level};

use crate::models::{effort_label, level_to_effort_value};

use super::{
    capabilities::{CONFIG_MODE_ID, CONFIG_MODEL_ID, CONFIG_THOUGHT_LEVEL_ID},
    domain::{
        ConfigChoice, ConfigChoiceGroup, ConfigChoicesIr, ConfigOptionCategoryIr, ConfigOptionIr,
    },
};

pub struct ProviderModelChoices {
    pub provider_id: String,
    pub choices: Vec<ConfigChoice>,
}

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

pub fn parse_thought_level_id(value: &str, levels: &[String]) -> Option<f64> {
    let trimmed = value.trim();
    if let Some(parsed) = level_to_effort_value(trimmed, levels) {
        return Some(parsed);
    }
    trimmed
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && (0.0..=1.0).contains(value))
}

pub fn thinking_to_level_id(thinking: f64, levels: &[String]) -> String {
    if levels.is_empty() {
        return effort_label(thinking).to_owned();
    }
    let clamped = if thinking.is_finite() {
        thinking.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if clamped == 0.0 {
        return "off".to_owned();
    }
    ThinkingValue::new(clamped)
        .and_then(|value| select_level(value, levels))
        .and_then(|index| levels.get(index))
        .cloned()
        .unwrap_or_else(|| "off".to_owned())
}

fn thought_level_choices(levels: &[String]) -> Vec<ConfigChoice> {
    let mut choices = Vec::with_capacity(levels.len() + 1);
    choices.push(ConfigChoice {
        id: "off".to_owned(),
        name: "Off".to_owned(),
        description: Some("Disable extended reasoning / thinking".to_owned()),
    });
    choices.extend(levels.iter().map(|level| ConfigChoice {
        id: level.clone(),
        name: level.clone(),
        description: None,
    }));
    choices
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

pub(crate) fn model_display_name(reference: &str, entry: &ModelEntry) -> String {
    match entry.display_name.as_deref() {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ => reference.to_owned(),
    }
}

fn model_options_ir(models: &[ProviderModelChoices]) -> ConfigChoicesIr {
    if models.len() == 1 {
        return ConfigChoicesIr::Ungrouped(models[0].choices.clone());
    }
    if models.is_empty() {
        return ConfigChoicesIr::Ungrouped(vec![ConfigChoice {
            id: "default".to_owned(),
            name: "default".to_owned(),
            description: None,
        }]);
    }
    ConfigChoicesIr::Grouped(
        models
            .iter()
            .map(|group| ConfigChoiceGroup {
                id: group.provider_id.clone(),
                name: group.provider_id.clone(),
                options: group.choices.clone(),
            })
            .collect(),
    )
}

fn first_model_choice(models: &[ProviderModelChoices]) -> Option<&str> {
    models
        .first()
        .and_then(|group| group.choices.first())
        .map(|choice| choice.id.as_str())
}

pub fn build_config_options(
    current_mode: ApprovalMode,
    bundled: bool,
    current_model: &str,
    models: &[ProviderModelChoices],
    current_thinking: f64,
    thought_levels: &[String],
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
    let selected_model = if current_model.is_empty() {
        first_model_choice(models).unwrap_or("default")
    } else {
        current_model
    };
    let mut options = vec![
        ConfigOptionIr {
            id: CONFIG_MODE_ID,
            name: "Permission mode",
            category: ConfigOptionCategoryIr::Mode,
            current_value: resolved_mode.as_str().to_owned(),
            options: ConfigChoicesIr::Ungrouped(mode_choices),
        },
        ConfigOptionIr {
            id: CONFIG_MODEL_ID,
            name: "Model",
            category: ConfigOptionCategoryIr::Model,
            current_value: selected_model.to_owned(),
            options: model_options_ir(models),
        },
    ];
    if !thought_levels.is_empty() {
        options.push(ConfigOptionIr {
            id: CONFIG_THOUGHT_LEVEL_ID,
            name: "Reasoning effort",
            category: ConfigOptionCategoryIr::ThoughtLevel,
            current_value: thinking_to_level_id(current_thinking, thought_levels),
            options: ConfigChoicesIr::Ungrouped(thought_level_choices(thought_levels)),
        });
    }
    options
}

fn to_v1_select_option(choice: &ConfigChoice) -> v1::schema::SessionConfigSelectOption {
    let mut item =
        v1::schema::SessionConfigSelectOption::new(choice.id.clone(), choice.name.clone());
    if let Some(description) = &choice.description {
        item = item.description(description.clone());
    }
    item
}

fn to_v1_select_options(options: &ConfigChoicesIr) -> v1::schema::SessionConfigSelectOptions {
    match options {
        ConfigChoicesIr::Ungrouped(choices) => v1::schema::SessionConfigSelectOptions::Ungrouped(
            choices.iter().map(to_v1_select_option).collect(),
        ),
        ConfigChoicesIr::Grouped(groups) => v1::schema::SessionConfigSelectOptions::Grouped(
            groups
                .iter()
                .map(|group| {
                    v1::schema::SessionConfigSelectGroup::new(
                        group.id.clone(),
                        group.name.clone(),
                        group.options.iter().map(to_v1_select_option).collect(),
                    )
                })
                .collect(),
        ),
    }
}

pub fn to_v1_config_options(options: &[ConfigOptionIr]) -> Vec<v1::schema::SessionConfigOption> {
    options
        .iter()
        .map(|option| {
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
                to_v1_select_options(&option.options),
            )
            .category(category)
        })
        .collect()
}

fn to_v2_select_option(choice: &ConfigChoice) -> v2::schema::SessionConfigSelectOption {
    let mut item =
        v2::schema::SessionConfigSelectOption::new(choice.id.clone(), choice.name.clone());
    if let Some(description) = &choice.description {
        item = item.description(description.clone());
    }
    item
}

fn to_v2_select_options(options: &ConfigChoicesIr) -> v2::schema::SessionConfigSelectOptions {
    match options {
        ConfigChoicesIr::Ungrouped(choices) => v2::schema::SessionConfigSelectOptions::Ungrouped(
            choices.iter().map(to_v2_select_option).collect(),
        ),
        ConfigChoicesIr::Grouped(groups) => v2::schema::SessionConfigSelectOptions::Grouped(
            groups
                .iter()
                .map(|group| {
                    v2::schema::SessionConfigSelectGroup::new(
                        group.id.clone(),
                        group.name.clone(),
                        group.options.iter().map(to_v2_select_option).collect(),
                    )
                })
                .collect(),
        ),
    }
}

pub fn to_v2_config_options(options: &[ConfigOptionIr]) -> Vec<v2::schema::SessionConfigOption> {
    options
        .iter()
        .map(|option| {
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
                to_v2_select_options(&option.options),
            )
            .category(category)
        })
        .collect()
}
