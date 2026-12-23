use super::entry::{MemoryEntry, MemoryEntryType};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SearchMatch {
    pub path: String,
    pub title: String,
    pub entry_type: MemoryEntryType,
    pub updated: String,
    pub hook: String,
}

pub(super) fn search(entries: &[MemoryEntry], query: &str, limit: usize) -> Vec<SearchMatch> {
    let needle = query.to_lowercase();
    let mut ordered: Vec<&MemoryEntry> = entries.iter().collect();
    ordered.sort_by(|a, b| a.path.cmp(&b.path));
    ordered
        .iter()
        .filter(|entry| {
            [&entry.title, &entry.hook, &entry.source, &entry.body]
                .iter()
                .any(|text| text.to_lowercase().contains(&needle))
        })
        .take(limit)
        .map(|entry| SearchMatch {
            path: entry.path.clone(),
            title: entry.title.clone(),
            entry_type: entry.entry_type,
            updated: entry.updated.clone(),
            hook: entry.hook.clone(),
        })
        .collect()
}
