use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MemoryEntryType {
    Fact,
    Decision,
    Preference,
    Reference,
}

impl MemoryEntryType {
    pub(crate) fn as_str(&self) -> &'static str {
        match self {
            Self::Fact => "fact",
            Self::Decision => "decision",
            Self::Preference => "preference",
            Self::Reference => "reference",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "fact" => Some(Self::Fact),
            "decision" => Some(Self::Decision),
            "preference" => Some(Self::Preference),
            "reference" => Some(Self::Reference),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MemoryEntry {
    pub path: String,
    pub title: String,
    pub entry_type: MemoryEntryType,
    pub hook: String,
    pub created: String,
    pub updated: String,
    pub source: String,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EntryDraft {
    pub title: String,
    pub entry_type: MemoryEntryType,
    pub hook: String,
    pub body: String,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EntryUpdate {
    pub title: Option<String>,
    pub hook: Option<String>,
    pub body: Option<String>,
    pub source: Option<String>,
}

impl EntryUpdate {
    pub(crate) fn is_empty(&self) -> bool {
        self.title.is_none() && self.hook.is_none() && self.body.is_none() && self.source.is_none()
    }

    pub(crate) fn apply(&self, entry: &mut MemoryEntry) {
        if let Some(title) = &self.title {
            entry.title.clone_from(title);
        }
        if let Some(hook) = &self.hook {
            entry.hook.clone_from(hook);
        }
        if let Some(body) = &self.body {
            entry.body.clone_from(body);
        }
        if let Some(source) = &self.source {
            entry.source.clone_from(source);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DraftError {
    Empty { field: &'static str },
    MultiLine { field: &'static str },
    EmptyUpdate,
}

pub(super) fn validate_draft(draft: &EntryDraft) -> Result<(), DraftError> {
    validate_field("title", &draft.title)?;
    validate_field("hook", &draft.hook)?;
    validate_field("source", &draft.source)?;
    if draft.body.trim().is_empty() {
        return Err(DraftError::Empty { field: "body" });
    }
    Ok(())
}

pub(super) fn validate_update(update: &EntryUpdate) -> Result<(), DraftError> {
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
pub(crate) enum EntryPathError {
    OutsideEntries,
    Traversal,
    Hidden,
    NotMarkdown,
    Separator,
}

pub(super) fn validate_entry_path(path: &str) -> Result<(), EntryPathError> {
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

pub(super) fn entry_file_name(title: &str, taken: &BTreeSet<String>) -> String {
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
