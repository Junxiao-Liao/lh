use std::path::Path;

use lh_core::api::config::{Configuration, IgnoredReason};
use lh_core::api::models::WireProtocol;

use super::{choice_values::choice_values, model::KeyRow};
use crate::theme;

const CORE_CONFIG_KEYS: &[&str] = &[
    "approval.mode",
    "approval.reviewer.model",
    "approval.reviewer.effort",
    "model",
    "thinking",
    "protocol",
    "compaction.fallback_context_window",
    "edit.mode",
    "edit.apply_model",
    "edit.apply_effort",
    "theme",
    "subagents.default_model",
    "subagents.default_effort",
    "subagents.models.explore",
    "subagents.efforts.explore",
    "subagents.models.general",
    "subagents.efforts.general",
    "subagents.general.enabled",
    "dynamic_workflows.default_model",
    "dynamic_workflows.default_effort",
    "dynamic_workflows.max_concurrent_agents",
    "dynamic_workflows.ultracode_keyword",
    "bash.foreground.stop_seconds",
    "goal.max_turns",
    "goal.max_turns_without_progress",
    "debug_log.max_bytes",
    "debug_log.max_files",
    "storage.max_sessions_per_project",
    "storage.max_session_age_days",
    "storage.max_project_bytes",
];

pub fn build_config_keys(
    configuration: &Configuration,
    extension_config_keys: &[String],
    workspace_root: &Path,
) -> Vec<KeyRow> {
    let mut rows: Vec<KeyRow> = CORE_CONFIG_KEYS
        .iter()
        .map(|name| KeyRow {
            name: (*name).to_owned(),
            value: configuration.resolved_text(name).unwrap_or("").to_owned(),
            source: configuration.source(name),
            options: key_options(name, workspace_root),
            is_unknown: false,
        })
        .collect();

    for name in extension_config_keys {
        if rows.iter().any(|row| row.name == *name) {
            continue;
        }
        rows.push(KeyRow {
            name: name.clone(),
            value: configuration.resolved_text(name).unwrap_or("").to_owned(),
            source: configuration.source(name),
            options: None,
            is_unknown: false,
        });
    }
    for (name, value, source) in configuration.resolved_under("ext.") {
        if rows.iter().any(|row| row.name == name) {
            continue;
        }
        rows.push(KeyRow {
            name: name.to_owned(),
            value: value.to_owned(),
            source,
            options: None,
            is_unknown: false,
        });
    }
    let unknown = configuration
        .ignored()
        .iter()
        .filter(|setting| setting.reason == IgnoredReason::Unknown)
        .map(|setting| KeyRow {
            name: setting.key.clone(),
            value: setting.stored.clone(),
            source: Some(setting.scope),
            options: None,
            is_unknown: true,
        });
    rows.extend(unknown);
    rows
}

pub fn wire_protocol_options() -> Vec<String> {
    WireProtocol::ALL
        .iter()
        .map(|protocol| protocol.as_str().to_owned())
        .collect()
}

fn key_options(name: &str, workspace_root: &Path) -> Option<Vec<String>> {
    if name == "theme" {
        return Some(theme::available_themes(workspace_root));
    }
    choice_values(name)
}
