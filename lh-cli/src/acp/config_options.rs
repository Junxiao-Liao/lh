use agent_client_protocol::{v1, v2};
use lh_core::api::models::{ModelEntry, ThinkingValue, select_level};
use lh_core::api::tools::ApprovalMode;

use crate::models::{effort_label, level_to_effort_value};

use super::{
    capabilities::{CONFIG_MODE_ID, CONFIG_MODEL_ID, CONFIG_THOUGHT_LEVEL_ID},
    domain::{
        ConfigChoice, ConfigChoiceGroup, ConfigChoicesIr, ConfigOptionCategoryIr, ConfigOptionIr,
    },
};

pub(super) struct ProviderModelChoices {
    pub provider_id: String,
    pub choices: Vec<ConfigChoice>,
}

pub(super) fn available_modes(bundled: bool) -> Vec<ApprovalMode> {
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

pub(super) fn parse_mode_id(value: &str, bundled: bool) -> Option<ApprovalMode> {
    let parsed = ApprovalMode::parse(value)?;
    if parsed == ApprovalMode::MoreAuto && !bundled {
        return None;
    }
    Some(parsed)
}

pub(super) fn parse_thought_level_id(value: &str, levels: &[String]) -> Option<f64> {
    let trimmed = value.trim();
    if let Some(parsed) = level_to_effort_value(trimmed, levels) {
        return Some(parsed);
    }
    trimmed
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && (0.0..=1.0).contains(value))
}

pub(super) fn thinking_to_level_id(thinking: f64, levels: &[String]) -> String {
    if levels.is_empty() {
        return effort_label(thinking).to_owned();
    }
    let clamped = if thinking.is_finite() {
        thinking.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if clamped <= 0.001 {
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
        name: rust_i18n::t!(super::strings::THOUGHT_OFF).to_string(),
        description: Some(rust_i18n::t!(super::strings::THOUGHT_OFF_DESCRIPTION).to_string()),
    });
    let mut seen = std::collections::HashSet::from(["off".to_owned(), "none".to_owned()]);
    choices.extend(
        levels
            .iter()
            .filter(|level| seen.insert(level.to_ascii_lowercase()))
            .map(|level| ConfigChoice {
                id: level.clone(),
                name: level.clone(),
                description: None,
            }),
    );
    choices
}

fn mode_label(mode: ApprovalMode) -> String {
    match mode {
        ApprovalMode::Manual => rust_i18n::t!(super::strings::MODE_MANUAL).to_string(),
        ApprovalMode::AllowEdits => rust_i18n::t!(super::strings::MODE_ALLOW_EDITS).to_string(),
        ApprovalMode::Auto => rust_i18n::t!(super::strings::MODE_AUTO).to_string(),
        ApprovalMode::MoreAuto => rust_i18n::t!(super::strings::MODE_MORE_AUTO).to_string(),
        ApprovalMode::Yolo => rust_i18n::t!(super::strings::MODE_YOLO).to_string(),
    }
}

fn mode_description(mode: ApprovalMode) -> String {
    match mode {
        ApprovalMode::Manual => rust_i18n::t!(super::strings::MODE_MANUAL_DESCRIPTION).to_string(),
        ApprovalMode::AllowEdits => {
            rust_i18n::t!(super::strings::MODE_ALLOW_EDITS_DESCRIPTION).to_string()
        }
        ApprovalMode::Auto => rust_i18n::t!(super::strings::MODE_AUTO_DESCRIPTION).to_string(),
        ApprovalMode::MoreAuto => {
            rust_i18n::t!(super::strings::MODE_MORE_AUTO_DESCRIPTION).to_string()
        }
        ApprovalMode::Yolo => rust_i18n::t!(super::strings::MODE_YOLO_DESCRIPTION).to_string(),
    }
}

pub(super) fn build_v1_mode_state(
    current: ApprovalMode,
    bundled: bool,
) -> v1::schema::SessionModeState {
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
    if let [single] = models {
        return ConfigChoicesIr::Ungrouped(single.choices.clone());
    }
    if models.is_empty() {
        return ConfigChoicesIr::Ungrouped(Vec::new());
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

pub(super) fn build_config_options(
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
            name: mode_label(mode),
            description: Some(mode_description(mode)),
        })
        .collect();
    let mut options = vec![ConfigOptionIr {
        id: CONFIG_MODE_ID,
        name: rust_i18n::t!(super::strings::CONFIG_PERMISSION_MODE).to_string(),
        category: ConfigOptionCategoryIr::Mode,
        current_value: resolved_mode.as_str().to_owned(),
        options: ConfigChoicesIr::Ungrouped(mode_choices),
    }];
    if !models.is_empty() {
        let selected_model = if current_model.contains('/') {
            current_model
        } else {
            ""
        };
        options.push(ConfigOptionIr {
            id: CONFIG_MODEL_ID,
            name: rust_i18n::t!(super::strings::CONFIG_MODEL).to_string(),
            category: ConfigOptionCategoryIr::Model,
            current_value: selected_model.to_owned(),
            options: model_options_ir(models),
        });
    }
    if !thought_levels.is_empty() {
        options.push(ConfigOptionIr {
            id: CONFIG_THOUGHT_LEVEL_ID,
            name: rust_i18n::t!(super::strings::CONFIG_THOUGHT_LEVEL).to_string(),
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

pub(super) fn to_v1_config_options(
    options: &[ConfigOptionIr],
) -> Vec<v1::schema::SessionConfigOption> {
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
                option.name.clone(),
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

pub(super) fn to_v2_config_options(
    options: &[ConfigOptionIr],
) -> Vec<v2::schema::SessionConfigOption> {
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
                option.name.clone(),
                option.current_value.clone(),
                to_v2_select_options(&option.options),
            )
            .category(category)
        })
        .collect()
}
