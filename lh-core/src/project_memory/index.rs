use super::entry::MemoryEntry;

/// The generated index: one line per entry plus a report line per omitted
/// entry. Empty text means the session has no project memory to inject.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemoryIndex {
    pub text: String,
}

impl MemoryIndex {
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
}

/// An entry the scan could not use, reported by path so the user can correct
/// the file without the index breaking.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OmittedEntry {
    pub path: String,
    pub reason: String,
}

/// Renders the index in path order: title link, type, absolute updated date
/// and the one-line hook, then the omission report. ASCII separators keep the
/// injected text terminal-stable.
pub fn render_index(entries: &[MemoryEntry], omitted: &[OmittedEntry]) -> MemoryIndex {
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::project_memory::entry::MemoryEntryType;

    fn entry(path: &str, title: &str) -> MemoryEntry {
        MemoryEntry {
            path: path.to_owned(),
            title: title.to_owned(),
            entry_type: MemoryEntryType::Decision,
            hook: "the hook".to_owned(),
            created: "2026-04-10".to_owned(),
            updated: "2026-04-12".to_owned(),
            source: "user statement".to_owned(),
            body: "the body".to_owned(),
        }
    }

    #[test]
    fn the_index_lists_one_line_per_entry_in_path_order() {
        let index = render_index(
            &[
                entry("entries/z.md", "Zeta"),
                entry("entries/a.md", "Alpha"),
            ],
            &[],
        );
        assert_eq!(
            index.text,
            "- [Alpha](entries/a.md) - decision - 2026-04-12 - the hook\n\
             - [Zeta](entries/z.md) - decision - 2026-04-12 - the hook"
        );
        assert!(!index.text.contains("the body"));
    }

    #[test]
    fn omitted_entries_are_reported_by_path_after_the_lines() {
        let index = render_index(
            &[entry("entries/a.md", "Alpha")],
            &[OmittedEntry {
                path: "entries/bad.md".to_owned(),
                reason: "missing hook".to_owned(),
            }],
        );
        assert!(index.text.ends_with("- omitted: entries/bad.md (missing hook)"));
    }

    #[test]
    fn no_entries_and_no_omissions_render_an_absent_index() {
        assert!(render_index(&[], &[]).is_empty());
        assert!(!render_index(&[], &[OmittedEntry {
            path: "entries/bad.md".to_owned(),
            reason: "unreadable".to_owned(),
        }])
        .is_empty());
    }
}