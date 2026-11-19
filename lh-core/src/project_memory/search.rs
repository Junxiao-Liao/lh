use super::entry::{MemoryEntry, MemoryEntryType};

/// One search hit: the index-line metadata, never a body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchMatch {
    pub path: String,
    pub title: String,
    pub entry_type: MemoryEntryType,
    pub updated: String,
    pub hook: String,
}

/// Case-insensitive lexical matching over title, hook, source and body, in
/// path order, bounded to `limit` hits.
pub fn search(entries: &[MemoryEntry], query: &str, limit: usize) -> Vec<SearchMatch> {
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn entry(path: &str, title: &str, body: &str) -> MemoryEntry {
        MemoryEntry {
            path: path.to_owned(),
            title: title.to_owned(),
            entry_type: MemoryEntryType::Fact,
            hook: "hook".to_owned(),
            created: "2026-04-10".to_owned(),
            updated: "2026-04-12".to_owned(),
            source: "user statement".to_owned(),
            body: body.to_owned(),
        }
    }

    #[test]
    fn search_matches_any_field_case_insensitively_and_stays_bounded() {
        let entries = vec![
            entry("entries/a.md", "Turso choice", "one database"),
            entry("entries/b.md", "Release freeze", "TURSO stays"),
            entry("entries/c.md", "Unrelated", "nothing here"),
        ];
        let hits = search(&entries, "turso", 10);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].path, "entries/a.md");
        assert_eq!(hits[1].title, "Release freeze");
        assert_eq!(search(&entries, "turso", 1).len(), 1);
        assert!(search(&entries, "absent", 10).is_empty());
        assert_eq!(search(&entries, "HOOK", 10).len(), 3);
    }
}