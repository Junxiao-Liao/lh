use crate::agents::CatalogEntry;

pub fn render_catalog_section(entries: &[CatalogEntry]) -> String {
    let mut lines = vec![
        "Available native lh subagents (delegate with the subagent tool; only the final report returns to you):"
            .to_owned(),
    ];
    for entry in entries {
        let runner = match &entry.model {
            Some(model) => format!("model: {model}"),
            None => "model: unconfigured".to_owned(),
        };
        let state = if entry.enabled {
            format!("{}; {runner}", entry.access.as_str())
        } else {
            format!(
                "{}; disabled, enable via /config; {runner}",
                entry.access.as_str()
            )
        };
        lines.push(format!("- {} ({state}): {}", entry.name, entry.description));
    }
    lines.join("\n")
}
