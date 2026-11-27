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
