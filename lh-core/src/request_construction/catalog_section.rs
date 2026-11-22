//! The volatile agent-catalog section: metadata only, placed after the plan
//! so a configuration change invalidates as little of the prefix as possible.
//! Agent prompts never enter the parent request.

use crate::agents::CatalogEntry;

pub fn render_catalog_section(entries: &[CatalogEntry]) -> String {
    let mut lines = vec![
        "Available subagents (delegate with the subagent tool; only the final report returns to you):"
            .to_owned(),
    ];
    for entry in entries {
        let model = match &entry.model {
            Some(model) => format!("model: {model}"),
            None => "model: unconfigured".to_owned(),
        };
        let state = if entry.enabled {
            format!("{}; {model}", entry.access.as_str())
        } else {
            format!("{}; disabled, enable via /config; {model}", entry.access.as_str())
        };
        lines.push(format!("- {} ({state}): {}", entry.name, entry.description));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use crate::session_events::ChildAccess;

    use super::*;

    #[test]
    fn the_section_names_access_model_and_state() {
        let entries = vec![
            CatalogEntry {
                name: "explore".into(),
                description: "investigate".into(),
                access: ChildAccess::ReadOnly,
                model: Some("p/m".into()),
                enabled: true,
            },
            CatalogEntry {
                name: "general".into(),
                description: "implement".into(),
                access: ChildAccess::Write,
                model: None,
                enabled: false,
            },
        ];
        let text = render_catalog_section(&entries);
        assert!(text.contains("- explore (read-only; model: p/m): investigate"));
        assert!(text.contains("general (write; disabled, enable via /config; model: unconfigured)"));
    }
}