//! The volatile agent-catalog section: metadata only, placed after the plan
//! so a configuration change invalidates as little of the prefix as possible.
//! Agent prompts never enter the parent request. Lists the active default
//! backend's agents in full plus a compact list of other configured backends.

use crate::agents::DelegationCatalog;

pub fn render_catalog_section(catalog: &DelegationCatalog) -> String {
    let mut lines = vec![format!(
        "Available subagents (default backend: {}; delegate with the subagent tool; only the final report returns to you):",
        catalog.default_backend
    )];
    if let Some(error) = &catalog.default_error {
        lines.push(format!("- default backend unavailable: {error}"));
    }
    for entry in &catalog.default_entries {
        let runner = match (&entry.harness, &entry.model) {
            (Some(harness), _) => format!("harness: {harness}"),
            (None, Some(model)) => format!("model: {model}"),
            (None, None) => "model: unconfigured".to_owned(),
        };
        let state = if entry.enabled {
            format!("{}; {runner}", entry.access.as_str())
        } else {
            format!("{}; disabled, enable via /config; {runner}", entry.access.as_str())
        };
        lines.push(format!("- {} ({state}): {}", entry.name, entry.description));
    }
    if !catalog.other_backends.is_empty() {
        lines.push("Other configured backends (pass backend to target in real time):".to_owned());
        for other in &catalog.other_backends {
            lines.push(format!("- {} ({})", other.name, other.summary));
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use crate::{
        agents::{CatalogEntry, OtherBackendSummary},
        session_events::ChildAccess,
    };

    use super::*;

    #[test]
    fn the_section_names_default_agents_and_other_backends() {
        let catalog = DelegationCatalog {
            default_backend: "lh".into(),
            default_error: None,
            default_entries: vec![
                CatalogEntry {
                    backend: "lh".into(),
                    name: "explore".into(),
                    description: "investigate".into(),
                    access: ChildAccess::ReadOnly,
                    model: Some("p/m".into()),
                    harness: None,
                    enabled: true,
                },
                CatalogEntry {
                    backend: "lh".into(),
                    name: "general".into(),
                    description: "implement".into(),
                    access: ChildAccess::Write,
                    model: None,
                    harness: None,
                    enabled: false,
                },
            ],
            other_backends: vec![OtherBackendSummary {
                name: "codex".into(),
                summary: "harness: codex-acp; codex harness".into(),
            }],
        };
        let text = render_catalog_section(&catalog);
        assert!(text.contains("default backend: lh"));
        assert!(text.contains("- explore (read-only; model: p/m): investigate"));
        assert!(text.contains("general (write; disabled, enable via /config; model: unconfigured)"));
        assert!(text.contains("Other configured backends"));
        assert!(text.contains("- codex (harness: codex-acp; codex harness)"));
    }

    #[test]
    fn an_external_default_shows_its_harness_and_lists_lh_compactly() {
        let catalog = DelegationCatalog {
            default_backend: "codex".into(),
            default_error: None,
            default_entries: vec![CatalogEntry {
                backend: "codex".into(),
                name: "codex".into(),
                description: "codex harness".into(),
                access: ChildAccess::Write,
                model: None,
                harness: Some("codex-acp".into()),
                enabled: true,
            }],
            other_backends: vec![OtherBackendSummary {
                name: "lh".into(),
                summary: "built-in subagents: explore, general".into(),
            }],
        };
        let text = render_catalog_section(&catalog);
        assert!(text.contains("default backend: codex"));
        assert!(text.contains("- codex (write; harness: codex-acp): codex harness"));
        assert!(text.contains("- lh (built-in subagents: explore, general)"));
    }

    #[test]
    fn a_broken_default_reports_the_error_without_falling_back() {
        let catalog = DelegationCatalog {
            default_backend: "missing".into(),
            default_error: Some("missing external backend missing".into()),
            default_entries: Vec::new(),
            other_backends: vec![OtherBackendSummary {
                name: "lh".into(),
                summary: "built-in subagents: explore, general".into(),
            }],
        };
        let text = render_catalog_section(&catalog);
        assert!(text.contains("default backend unavailable: missing external backend missing"));
        assert!(text.contains("- lh (built-in subagents: explore, general)"));
    }
}
