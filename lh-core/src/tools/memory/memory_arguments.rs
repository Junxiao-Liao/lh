use rust_i18n::t;
use serde_json::Value;

use crate::project_memory::{EntryDraft, EntryUpdate, MemoryEntryType};

use super::strings::{
    ACTION_REQUIRED, ACTION_VALUE, ARGUMENTS_OBJECT, FIELD_REQUIRED, FIELD_STRING, NUMBER_VALUE,
    TYPE_VALUE, UNKNOWN_KEY,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemoryAction {
    Remember(EntryDraft),
    Update { path: String, changes: EntryUpdate },
    Forget { path: String },
    Search { query: String },
    Read {
        path: String,
        offset: Option<u64>,
        limit: Option<u64>,
    },
}

#[derive(Debug)]
pub enum ArgumentError {
    NotAnObject,
    MissingAction,
    InvalidAction { value: String },
    UnknownKey { key: String },
    MissingField { field: &'static str },
    InvalidField { field: &'static str },
    InvalidType { value: String },
    InvalidNumber { field: &'static str },
}

impl ArgumentError {
    pub fn message(&self) -> String {
        match self {
            Self::NotAnObject => t!(ARGUMENTS_OBJECT),
            Self::MissingAction => t!(ACTION_REQUIRED),
            Self::InvalidAction { value } => t!(ACTION_VALUE, value = value.as_str()),
            Self::UnknownKey { key } => t!(UNKNOWN_KEY, key = key.as_str()),
            Self::MissingField { field } => t!(FIELD_REQUIRED, field = field),
            Self::InvalidField { field } => t!(FIELD_STRING, field = field),
            Self::InvalidType { value } => t!(TYPE_VALUE, value = value.as_str()),
            Self::InvalidNumber { field } => t!(NUMBER_VALUE, field = field),
        }
        .to_string()
    }
}

const KEYS: [&str; 10] = [
    "action", "title", "type", "hook", "body", "source", "path", "query", "offset", "limit",
];

pub fn parse_arguments(arguments: &str) -> Result<MemoryAction, ArgumentError> {
    let Value::Object(object) = serde_json::from_str(arguments).unwrap_or(Value::Null) else {
        return Err(ArgumentError::NotAnObject);
    };
    for key in object.keys() {
        if !KEYS.contains(&key.as_str()) {
            return Err(ArgumentError::UnknownKey { key: key.clone() });
        }
    }
    let action = string_field(&object, "action")?.ok_or(ArgumentError::MissingAction)?;
    match action.as_str() {
        "remember" => {
            let title = required_string(&object, "title")?;
            let type_value = required_string(&object, "type")?;
            let entry_type = MemoryEntryType::parse(&type_value)
                .ok_or(ArgumentError::InvalidType { value: type_value })?;
            Ok(MemoryAction::Remember(EntryDraft {
                title,
                entry_type,
                hook: required_string(&object, "hook")?,
                body: required_string(&object, "body")?,
                source: required_string(&object, "source")?,
            }))
        }
        "update" => Ok(MemoryAction::Update {
            path: required_string(&object, "path")?,
            changes: EntryUpdate {
                title: string_field(&object, "title")?,
                hook: string_field(&object, "hook")?,
                body: string_field(&object, "body")?,
                source: string_field(&object, "source")?,
            },
        }),
        "forget" => Ok(MemoryAction::Forget {
            path: required_string(&object, "path")?,
        }),
        "search" => Ok(MemoryAction::Search {
            query: required_string(&object, "query")?,
        }),
        "read" => Ok(MemoryAction::Read {
            path: required_string(&object, "path")?,
            offset: positive_number(&object, "offset")?,
            limit: positive_number(&object, "limit")?,
        }),
        other => Err(ArgumentError::InvalidAction {
            value: other.to_owned(),
        }),
    }
}

fn string_field(
    object: &serde_json::Map<String, Value>,
    field: &'static str,
) -> Result<Option<String>, ArgumentError> {
    match object.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if !value.trim().is_empty() => Ok(Some(value.clone())),
        Some(_) => Err(ArgumentError::InvalidField { field }),
    }
}

fn required_string(
    object: &serde_json::Map<String, Value>,
    field: &'static str,
) -> Result<String, ArgumentError> {
    string_field(object, field)?.ok_or(ArgumentError::MissingField { field })
}

fn positive_number(
    object: &serde_json::Map<String, Value>,
    field: &'static str,
) -> Result<Option<u64>, ArgumentError> {
    match object.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .filter(|number| *number >= 1)
            .map(Some)
            .ok_or(ArgumentError::InvalidNumber { field }),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn every_action_parses_with_its_fields() {
        let remember = parse_arguments(
            r#"{"action":"remember","title":"T","type":"fact","hook":"h","body":"b","source":"s"}"#,
        )
        .unwrap();
        assert!(matches!(remember, MemoryAction::Remember(draft) if draft.title == "T" && draft.entry_type == MemoryEntryType::Fact));
        let update = parse_arguments(
            r#"{"action":"update","path":"entries/t.md","body":"new"}"#,
        )
        .unwrap();
        assert!(matches!(update, MemoryAction::Update { path, changes } if path == "entries/t.md" && changes.body.as_deref() == Some("new") && changes.title.is_none()));
        assert!(matches!(
            parse_arguments(r#"{"action":"forget","path":"entries/t.md"}"#).unwrap(),
            MemoryAction::Forget { .. }
        ));
        assert!(matches!(
            parse_arguments(r#"{"action":"search","query":"turso"}"#).unwrap(),
            MemoryAction::Search { query } if query == "turso"
        ));
        assert!(matches!(
            parse_arguments(r#"{"action":"read","path":"entries/t.md","offset":2,"limit":5}"#)
                .unwrap(),
            MemoryAction::Read { offset: Some(2), limit: Some(5), .. }
        ));
    }

    #[test]
    fn malformed_arguments_are_refused_by_class() {
        assert!(matches!(parse_arguments("x"), Err(ArgumentError::NotAnObject)));
        assert!(matches!(parse_arguments("{}"), Err(ArgumentError::MissingAction)));
        assert!(matches!(
            parse_arguments(r#"{"action":"list"}"#),
            Err(ArgumentError::InvalidAction { .. })
        ));
        assert!(matches!(
            parse_arguments(r#"{"action":"search","query":"q","extra":1}"#),
            Err(ArgumentError::UnknownKey { .. })
        ));
        assert!(matches!(
            parse_arguments(r#"{"action":"remember","title":"T"}"#),
            Err(ArgumentError::MissingField { field: "type" })
        ));
        assert!(matches!(
            parse_arguments(r#"{"action":"forget","path":" "}"#),
            Err(ArgumentError::InvalidField { field: "path" })
        ));
        assert!(matches!(
            parse_arguments(r#"{"action":"remember","title":"T","type":"note","hook":"h","body":"b","source":"s"}"#),
            Err(ArgumentError::InvalidType { .. })
        ));
        assert!(matches!(
            parse_arguments(r#"{"action":"read","path":"entries/t.md","offset":0}"#),
            Err(ArgumentError::InvalidNumber { field: "offset" })
        ));
        assert!(matches!(
            parse_arguments(r#"{"action":"search","query":"  "}"#),
            Err(ArgumentError::InvalidField { field: "query" })
        ));
    }
}