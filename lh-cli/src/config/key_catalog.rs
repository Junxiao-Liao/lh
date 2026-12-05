use std::path::Path;

use lh_core::{Configuration, WireProtocol};

use super::model::KeyRow;
use crate::theme;

const CORE_CONFIG_KEYS: &[&str] = &[
    "approval.mode",
    "approval.reviewer.model",
    "approval.reviewer.effort",
    "model",
    "thinking",
    "protocol",
    "edit.mode",
    "edit.apply_model",
    "edit.apply_effort",
    "theme",
    "notifications.enabled",
    "keymap.overrides",
    "subagents.backend",
    "subagents.default_model",
    "subagents.default_effort",
    "subagents.models.explore",
    "subagents.efforts.explore",
    "subagents.models.general",
    "subagents.efforts.general",
    "subagents.general.enabled",
    "dynamic_workflows.backend",
    "dynamic_workflows.default_model",
    "dynamic_workflows.default_effort",
    "research.search_tools",
    "research.fetch_tools",
    "research.default_depth",
    "research.parallel",
    "research.model",
    "research.effort",
    "debug_log.max_bytes",
    "debug_log.max_files",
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
        });
    }
    for (name, value, source) in configuration.resolved_under(lh_core::EXTERNAL_PREFIX) {
        rows.push(KeyRow {
            name: name.to_owned(),
            value: value.to_owned(),
            source,
            options: None,
        });
    }
    rows
}

pub fn wire_protocol_options() -> Vec<String> {
    WireProtocol::ALL
        .iter()
        .map(|protocol| protocol.as_str().to_owned())
        .collect()
}

fn key_options(name: &str, workspace_root: &Path) -> Option<Vec<String>> {
    match name {
        "protocol" => Some(wire_protocol_options()),
        "edit.mode" => Some(
            ["exact", "hashline", "search_replace", "patch", "lazy"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
        ),
        "theme" => Some(theme::available_themes(workspace_root)),
        "approval.mode" => Some(approval_mode_options()),
        "notifications.enabled" | "subagents.general.enabled" | "research.parallel" => {
            Some(vec!["true".to_owned(), "false".to_owned()])
        }
        "research.default_depth" => Some(
            ["quick", "standard", "deep"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
        ),
        _ => None,
    }
}

#[cfg(feature = "bundled")]
fn approval_mode_options() -> Vec<String> {
    ["manual", "allow_edits", "auto", "more_auto", "yolo"]
        .into_iter()
        .map(str::to_owned)
        .collect()
}

#[cfg(not(feature = "bundled"))]
fn approval_mode_options() -> Vec<String> {
    ["manual", "allow_edits", "auto", "yolo"]
        .into_iter()
        .map(str::to_owned)
        .collect()
}
