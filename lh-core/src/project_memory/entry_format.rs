use rust_i18n::t;

use super::{
    date::valid_date,
    entry::{MemoryEntry, MemoryEntryType},
    strings::{FORMAT_BODY, FORMAT_DATE, FORMAT_DELIMITERS, FORMAT_FIELD, FORMAT_TYPE},
};

const FIELDS: [&str; 6] = ["title", "type", "hook", "created", "updated", "source"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormatError {
    Delimiters,
    Field { key: String },
    Type { value: String },
    Date { field: &'static str, value: String },
    Body,
}

impl std::fmt::Display for FormatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Delimiters => write!(f, "{}", t!(FORMAT_DELIMITERS)),
            Self::Field { key } => write!(f, "{}", t!(FORMAT_FIELD, key = key.as_str())),
            Self::Type { value } => write!(f, "{}", t!(FORMAT_TYPE, value = value.as_str())),
            Self::Date { field, value } => write!(
                f,
                "{}",
                t!(FORMAT_DATE, field = field, value = value.as_str())
            ),
            Self::Body => write!(f, "{}", t!(FORMAT_BODY)),
        }
    }
}

/// Parses the fixed frontmatter-and-body entry format. Values are single
/// `key: value` lines; anything else is a format error reported by the caller
/// with the entry's path.
pub fn parse(path: &str, text: &str) -> Result<MemoryEntry, FormatError> {
    let normalized = text.strip_prefix('\u{feff}').unwrap_or(text).replace("\r\n", "\n");
    let mut lines = normalized.lines();
    if lines.next() != Some("---") {
        return Err(FormatError::Delimiters);
    }
    let mut values: Vec<(&str, &str)> = Vec::new();
    let mut closed = false;
    for line in lines.by_ref() {
        if line == "---" {
            closed = true;
            break;
        }
        let Some((key, value)) = line.split_once(':') else {
            return Err(FormatError::Field {
                key: line.trim().to_owned(),
            });
        };
        let key = key.trim();
        let value = value.trim();
        if !FIELDS.contains(&key) || value.is_empty() || values.iter().any(|(seen, _)| *seen == key)
        {
            return Err(FormatError::Field {
                key: key.to_owned(),
            });
        }
        values.push((key, value));
    }
    if !closed {
        return Err(FormatError::Delimiters);
    }
    for name in FIELDS {
        if !values.iter().any(|(key, _)| *key == name) {
            return Err(FormatError::Field {
                key: name.to_owned(),
            });
        }
    }
    let field = |name: &str| -> Result<&str, FormatError> {
        values
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| *value)
            .ok_or(FormatError::Field {
                key: name.to_owned(),
            })
    };
    let entry_type = MemoryEntryType::parse(field("type")?).ok_or_else(|| FormatError::Type {
        value: field("type").unwrap_or_default().to_owned(),
    })?;
    for date_field in ["created", "updated"] {
        let value = field(date_field)?;
        if !valid_date(value) {
            return Err(FormatError::Date {
                field: if date_field == "created" {
                    "created"
                } else {
                    "updated"
                },
                value: value.to_owned(),
            });
        }
    }
    let body = lines.collect::<Vec<_>>().join("\n").trim().to_owned();
    if body.is_empty() {
        return Err(FormatError::Body);
    }
    Ok(MemoryEntry {
        path: path.to_owned(),
        title: field("title")?.to_owned(),
        entry_type,
        hook: field("hook")?.to_owned(),
        created: field("created")?.to_owned(),
        updated: field("updated")?.to_owned(),
        source: field("source")?.to_owned(),
        body,
    })
}

/// Renders the canonical entry file: fixed field order, one blank line before
/// the body, one trailing newline.
pub fn render(entry: &MemoryEntry) -> String {
    format!(
        "---\ntitle: {}\ntype: {}\nhook: {}\ncreated: {}\nupdated: {}\nsource: {}\n---\n\n{}\n",
        entry.title,
        entry.entry_type.as_str(),
        entry.hook,
        entry.created,
        entry.updated,
        entry.source,
        entry.body
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn entry() -> MemoryEntry {
        MemoryEntry {
            path: "entries/one-database-per-session.md".to_owned(),
            title: "One database per session".to_owned(),
            entry_type: MemoryEntryType::Fact,
            hook: "one database per session until release".to_owned(),
            created: "2026-04-10".to_owned(),
            updated: "2026-04-12".to_owned(),
            source: "user statement in conversation".to_owned(),
            body: "A session keeps one Turso database until the release freeze.".to_owned(),
        }
    }

    #[test]
    fn entries_round_trip_through_the_format() {
        let text = render(&entry());
        assert_eq!(parse("entries/one-database-per-session.md", &text).unwrap(), entry());
        assert!(text.ends_with('\n'));
        assert!(!text.ends_with("\n\n"));
    }

    #[test]
    fn crlf_and_bom_normalize_away() {
        let text = render(&entry()).replace('\n', "\r\n");
        let with_bom = format!("\u{feff}{text}");
        assert_eq!(parse("entries/one.md", &with_bom).unwrap().title, entry().title);
    }

    #[test]
    fn field_order_does_not_matter_and_values_may_contain_colons() {
        let text = "---\nsource: user said: keep it\ntype: decision\nupdated: 2026-04-12\ncreated: 2026-04-10\nhook: keep it\ntitle: Keep it\n---\n\nbody\n";
        let parsed = parse("entries/keep-it.md", text).unwrap();
        assert_eq!(parsed.source, "user said: keep it");
        assert_eq!(parsed.entry_type, MemoryEntryType::Decision);
    }

    #[test]
    fn malformed_entries_fail_by_class() {
        assert_eq!(parse("entries/a.md", "no frontmatter"), Err(FormatError::Delimiters));
        assert_eq!(
            parse("entries/a.md", "---\ntitle: x\n"),
            Err(FormatError::Delimiters)
        );
        let missing = render(&entry()).replace("hook: one database per session until release\n", "");
        assert!(matches!(parse("entries/a.md", &missing), Err(FormatError::Field { key }) if key == "hook"));
        let unknown = render(&entry()).replace("type: fact", "type: fact\nextra: x");
        assert!(matches!(parse("entries/a.md", &unknown), Err(FormatError::Field { key }) if key == "extra"));
        let duplicate = render(&entry()).replace("type: fact", "type: fact\ntype: decision");
        assert!(matches!(parse("entries/a.md", &duplicate), Err(FormatError::Field { key }) if key == "type"));
        let empty = render(&entry()).replace("source: user statement in conversation", "source: ");
        assert!(matches!(parse("entries/a.md", &empty), Err(FormatError::Field { key }) if key == "source"));
        let bad_type = render(&entry()).replace("type: fact", "type: note");
        assert!(matches!(parse("entries/a.md", &bad_type), Err(FormatError::Type { value }) if value == "note"));
        let bad_date = render(&entry()).replace("updated: 2026-04-12", "updated: 2026-02-30");
        assert!(matches!(parse("entries/a.md", &bad_date), Err(FormatError::Date { field: "updated", .. })));
        let no_body = render(&entry()).replace("A session keeps one Turso database until the release freeze.", "  ");
        assert_eq!(parse("entries/a.md", &no_body), Err(FormatError::Body));
    }
}