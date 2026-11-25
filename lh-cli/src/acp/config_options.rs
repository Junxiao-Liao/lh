use agent_client_protocol::{v1, v2};
use lh_core::{ApprovalMode, ModelEntry, ProviderSet};

use super::capabilities::{CONFIG_MODE_ID, CONFIG_MODEL_ID};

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

pub fn build_v1_config_options(
    current_mode: ApprovalMode,
    bundled: bool,
    current_model: &str,
    models: &[(String, String)],
) -> Vec<v1::schema::SessionConfigOption> {
    let resolved_mode = current_mode.resolved_for_variant(bundled);
    let mode_choices: Vec<v1::schema::SessionConfigSelectOption> = available_modes(bundled)
        .into_iter()
        .map(|mode| {
            v1::schema::SessionConfigSelectOption::new(mode.as_str(), mode_label(mode))
                .description(mode_description(mode))
        })
        .collect();
    let model_choices: Vec<v1::schema::SessionConfigSelectOption> = models
        .iter()
        .map(|(id, name)| v1::schema::SessionConfigSelectOption::new(id.clone(), name.clone()))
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
        v1::schema::SessionConfigOption::select(
            CONFIG_MODE_ID,
            "Permission mode",
            resolved_mode.as_str(),
            mode_choices,
        )
        .category(v1::schema::SessionConfigOptionCategory::Mode),
        v1::schema::SessionConfigOption::select(
            CONFIG_MODEL_ID,
            "Model",
            selected_model.to_owned(),
            model_choices,
        )
        .category(v1::schema::SessionConfigOptionCategory::Model),
    ]
}

pub fn build_v2_config_options(
    current_mode: ApprovalMode,
    bundled: bool,
    current_model: &str,
    models: &[(String, String)],
) -> Vec<v2::schema::SessionConfigOption> {
    let resolved_mode = current_mode.resolved_for_variant(bundled);
    let mode_choices: Vec<v2::schema::SessionConfigSelectOption> = available_modes(bundled)
        .into_iter()
        .map(|mode| {
            v2::schema::SessionConfigSelectOption::new(mode.as_str(), mode_label(mode))
                .description(mode_description(mode))
        })
        .collect();
    let model_choices: Vec<v2::schema::SessionConfigSelectOption> = models
        .iter()
        .map(|(id, name)| v2::schema::SessionConfigSelectOption::new(id.clone(), name.clone()))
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
        v2::schema::SessionConfigOption::select(
            CONFIG_MODE_ID,
            "Permission mode",
            resolved_mode.as_str(),
            mode_choices,
        )
        .category(v2::schema::SessionConfigOptionCategory::Mode),
        v2::schema::SessionConfigOption::select(
            CONFIG_MODEL_ID,
            "Model",
            selected_model.to_owned(),
            model_choices,
        )
        .category(v2::schema::SessionConfigOptionCategory::Model),
    ]
}
