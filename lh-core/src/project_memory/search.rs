use super::entry::{MemoryEntry, MemoryEntryType};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SearchMatch {
    pub path: String,
    pub title: String,
    pub entry_type: MemoryEntryType,
    pub updated: String,
    pub hook: String,
}

pub(super) fn search(entries: &[MemoryEntry], query: &str) -> Vec<SearchMatch> {
    let needle = query.to_lowercase();
    let mut matches: Vec<(usize, &MemoryEntry)> = entries
        .iter()
        .filter_map(|entry| {
            [&entry.title, &entry.hook, &entry.source, &entry.body]
                .iter()
                .position(|text| text.to_lowercase().contains(&needle))
                .map(|field| (field, entry))
        })
        .collect();
    matches.sort_by_key(|(field, entry)| (*field, &entry.path));
    matches
        .into_iter()
        .map(|(_, entry)| SearchMatch {
            path: entry.path.clone(),
            title: entry.title.clone(),
            entry_type: entry.entry_type,
            updated: entry.updated.clone(),
            hook: entry.hook.clone(),
        })
        .collect()
}
