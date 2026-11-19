use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemoryEntryType {
    Fact,
    Decision,
    Preference,
    Reference,
}

impl MemoryEntryType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Fact => "fact",
            Self::Decision => "decision",
            Self::Preference => "preference",
            Self::Reference => "reference",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "fact" => Some(Self::Fact),
            "decision" => Some(Self::Decision),
            "preference" => Some(Self::Preference),
            "reference" => Some(Self::Reference),
            _ => None,
        }
    }
}

/// One project memory entry. `path` is relative to the memory root
/// (`entries/<name>.md`); the dates are absolute `YYYY-MM-DD` values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryEntry {
    pub path: String,
    pub title: String,
    pub entry_type: MemoryEntryType,
    pub hook: String,
    pub created: String,
    pub updated: String,
    pub source: String,
    pub body: String,
}

/// The fields a remember supplies; the store assigns the path and dates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryDraft {
    pub title: String,
    pub entry_type: MemoryEntryType,
    pub hook: String,
    pub body: String,
    pub source: String,
}

/// The fields an update may replace; `None` keeps the stored value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryUpdate {
    pub title: Option<String>,
    pub hook: Option<String>,
    pub body: Option<String>,
    pub source: Option<String>,
}

impl EntryUpdate {
    pub fn is_empty(&self) -> bool {
        self.title.is_none() && self.hook.is_none() && self.body.is_none() && self.source.is_none()
    }

    pub fn apply(&self, entry: &mut MemoryEntry) {
        if let Some(title) = &self.title {
            entry.title = title.clone();
        }
        if let Some(hook) = &self.hook {
            entry.hook = hook.clone();
        }
        if let Some(body) = &self.body {
            entry.body = body.clone();
        }
        if let Some(source) = &self.source {
            entry.source = source.clone();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftError {
    Empty { field: &'static str },
    MultiLine { field: &'static str },
    EmptyUpdate,
}

pub fn validate_draft(draft: &EntryDraft) -> Result<(), DraftError> {
    validate_field("title", &draft.title)?;
    validate_field("hook", &draft.hook)?;
    validate_field("source", &draft.source)?;
    if draft.body.trim().is_empty() {
        return Err(DraftError::Empty { field: "body" });
    }
    Ok(())
}

pub fn validate_update(update: &EntryUpdate) -> Result<(), DraftError> {
    if update.is_empty() {
        return Err(DraftError::EmptyUpdate);
    }
    for (field, value) in [
        ("title", &update.title),
        ("hook", &update.hook),
        ("source", &update.source),
    ] {
        if let Some(value) = value {
            validate_field(field, value)?;
        }
    }
    if let Some(body) = &update.body
        && body.trim().is_empty()
    {
        return Err(DraftError::Empty { field: "body" });
    }
    Ok(())
}

fn validate_field(field: &'static str, value: &str) -> Result<(), DraftError> {
    if value.trim().is_empty() {
        return Err(DraftError::Empty { field });
    }
    if value.lines().count() > 1 {
        return Err(DraftError::MultiLine { field });
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryPathError {
    OutsideEntries,
    Traversal,
    Hidden,
    NotMarkdown,
    Separator,
}

/// Validates a tool-supplied entry path: exactly `entries/<name>.md` relative
/// to the memory root, with no traversal, hidden name or embedded separator.
pub fn validate_entry_path(path: &str) -> Result<(), EntryPathError> {
    let Some(name) = path.strip_prefix("entries/") else {
        return Err(EntryPathError::OutsideEntries);
    };
    if name.contains("..") {
        return Err(EntryPathError::Traversal);
    }
    if name.starts_with('.') {
        return Err(EntryPathError::Hidden);
    }
    let Some(stem) = name.strip_suffix(".md") else {
        return Err(EntryPathError::NotMarkdown);
    };
    if stem.is_empty() {
        return Err(EntryPathError::NotMarkdown);
    }
    if name.contains(['/', '\\']) || name.chars().any(char::is_control) {
        return Err(EntryPathError::Separator);
    }
    Ok(())
}

const SLUG_MAX_CHARS: usize = 60;

/// Derives a collision-free entry file name from the title: lowercase ASCII
/// words joined by hyphens, with a numeric suffix when the name is taken.
pub fn entry_file_name(title: &str, taken: &BTreeSet<String>) -> String {
    let mut slug = String::new();
    let mut pending_hyphen = false;
    for character in title.chars() {
        if character.is_ascii_alphanumeric() {
            if slug.chars().count() >= SLUG_MAX_CHARS {
                break;
            }
            if pending_hyphen && !slug.is_empty() {
                slug.push('-');
            }
            pending_hyphen = false;
            slug.push(character.to_ascii_lowercase());
        } else {
            pending_hyphen = true;
        }
    }
    let mut slug: String = slug.chars().take(SLUG_MAX_CHARS).collect();
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        slug.push_str("entry");
    }
    let base = slug.clone();
    let mut candidate = format!("{base}.md");
    let mut suffix = 2;
    while taken.contains(&candidate) {
        candidate = format!("{base}-{suffix}.md");
        suffix += 1;
    }
    candidate
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn draft() -> EntryDraft {
        EntryDraft {
            title: "One database per session".to_owned(),
            entry_type: MemoryEntryType::Fact,
            hook: "one database per session until release".to_owned(),
            body: "A session keeps one Turso database until the release freeze.".to_owned(),
            source: "user statement in conversation".to_owned(),
        }
    }

    #[test]
    fn entry_types_round_trip_their_protocol_values() {
        for entry_type in [
            MemoryEntryType::Fact,
            MemoryEntryType::Decision,
            MemoryEntryType::Preference,
            MemoryEntryType::Reference,
        ] {
            assert_eq!(MemoryEntryType::parse(entry_type.as_str()), Some(entry_type));
        }
        assert_eq!(MemoryEntryType::parse("note"), None);
    }

    #[test]
    fn drafts_require_every_field_and_single_line_metadata() {
        assert!(validate_draft(&draft()).is_ok());
        let mut empty = draft();
        empty.source = "  ".to_owned();
        assert_eq!(
            validate_draft(&empty),
            Err(DraftError::Empty { field: "source" })
        );
        let mut multiline = draft();
        multiline.hook = "one\ntwo".to_owned();
        assert_eq!(
            validate_draft(&multiline),
            Err(DraftError::MultiLine { field: "hook" })
        );
        let mut empty_body = draft();
        empty_body.body = "\n \n".to_owned();
        assert_eq!(
            validate_draft(&empty_body),
            Err(DraftError::Empty { field: "body" })
        );
    }

    #[test]
    fn updates_change_at_least_one_field_and_keep_the_rest() {
        assert_eq!(
            validate_update(&EntryUpdate {
                title: None,
                hook: None,
                body: None,
                source: None,
            }),
            Err(DraftError::EmptyUpdate)
        );
        let update = EntryUpdate {
            title: Some("New title".to_owned()),
            hook: None,
            body: Some("new body".to_owned()),
            source: None,
        };
        assert!(validate_update(&update).is_ok());
        let mut entry = MemoryEntry {
            path: "entries/one.md".to_owned(),
            title: draft().title,
            entry_type: MemoryEntryType::Fact,
            hook: draft().hook,
            created: "2026-04-10".to_owned(),
            updated: "2026-04-10".to_owned(),
            source: draft().source,
            body: draft().body,
        };
        update.apply(&mut entry);
        assert_eq!(entry.title, "New title");
        assert_eq!(entry.body, "new body");
        assert_eq!(entry.hook, draft().hook);
        assert_eq!(entry.source, draft().source);
    }

    #[test]
    fn entry_paths_stay_inside_entries_and_reject_each_escape_class() {
        assert!(validate_entry_path("entries/one-database.md").is_ok());
        assert_eq!(
            validate_entry_path("one.md"),
            Err(EntryPathError::OutsideEntries)
        );
        assert_eq!(
            validate_entry_path("/abs/entries/one.md"),
            Err(EntryPathError::OutsideEntries)
        );
        assert_eq!(
            validate_entry_path("entries/../config.db"),
            Err(EntryPathError::Traversal)
        );
        assert_eq!(
            validate_entry_path("entries/.hidden.md"),
            Err(EntryPathError::Hidden)
        );
        assert_eq!(
            validate_entry_path("entries/one.txt"),
            Err(EntryPathError::NotMarkdown)
        );
        assert_eq!(
            validate_entry_path("entries/.md"),
            Err(EntryPathError::Hidden)
        );
        assert_eq!(
            validate_entry_path("entries/nested/one.md"),
            Err(EntryPathError::Separator)
        );
        assert_eq!(
            validate_entry_path("entries/one\\two.md"),
            Err(EntryPathError::Separator)
        );
    }

    #[test]
    fn file_names_slugify_titles_and_dodge_collisions() {
        let taken = BTreeSet::new();
        assert_eq!(
            entry_file_name("One database per session", &taken),
            "one-database-per-session.md"
        );
        assert_eq!(entry_file_name("  ", &taken), "entry.md");
        assert_eq!(entry_file_name("数据库", &taken), "entry.md");
        let mut taken = BTreeSet::new();
        taken.insert("one-database-per-session.md".to_owned());
        taken.insert("one-database-per-session-2.md".to_owned());
        assert_eq!(
            entry_file_name("One database per session", &taken),
            "one-database-per-session-3.md"
        );
        let long = "word ".repeat(40);
        let name = entry_file_name(&long, &BTreeSet::new());
        assert!(name.len() <= SLUG_MAX_CHARS + 3);
        assert!(!name.contains("--"));
    }
}