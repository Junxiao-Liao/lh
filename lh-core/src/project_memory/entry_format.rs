use rust_i18n::t;

use super::{
    date::valid_date,
    entry::{MemoryEntry, MemoryEntryType},
    strings::{FORMAT_BODY, FORMAT_DATE, FORMAT_DELIMITERS, FORMAT_FIELD, FORMAT_TYPE},
};

const FIELDS: [&str; 6] = ["title", "type", "hook", "created", "updated", "source"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum FormatError {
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

pub(super) fn parse(path: &str, text: &str) -> Result<MemoryEntry, FormatError> {
    let normalized = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .replace("\r\n", "\n");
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
            .ok_or_else(|| FormatError::Field {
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

pub(crate) fn render(entry: &MemoryEntry) -> String {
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
