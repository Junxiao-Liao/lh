use super::entry::MemoryEntry;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MemoryIndex {
    pub text: String,
}

impl MemoryIndex {
    pub(crate) fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct OmittedEntry {
    pub path: String,
    pub reason: String,
}

pub(super) fn render_index(entries: &[MemoryEntry], omitted: &[OmittedEntry]) -> MemoryIndex {
    let mut ordered: Vec<&MemoryEntry> = entries.iter().collect();
    ordered.sort_by(|a, b| a.path.cmp(&b.path));
    let mut lines: Vec<String> = ordered
        .iter()
        .map(|entry| {
            format!(
                "- [{}]({}) - {} - {} - {}",
                entry.title,
                entry.path,
                entry.entry_type.as_str(),
                entry.updated,
                entry.hook
            )
        })
        .collect();
    let mut omitted_ordered: Vec<&OmittedEntry> = omitted.iter().collect();
    omitted_ordered.sort_by(|a, b| a.path.cmp(&b.path));
    for entry in omitted_ordered {
        lines.push(format!("- omitted: {} ({})", entry.path, entry.reason));
    }
    MemoryIndex {
        text: lines.join("\n"),
    }
}
