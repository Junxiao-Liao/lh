use rust_i18n::t;
use serde_json::Value;

use crate::project_memory::{EntryDraft, EntryUpdate, MemoryEntryType};

use super::strings::{
    ACTION_REQUIRED, ACTION_VALUE, ARGUMENTS_OBJECT, FIELD_REQUIRED, FIELD_STRING, NUMBER_VALUE,
    TYPE_VALUE, UNKNOWN_KEY,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum MemoryAction {
    Remember(EntryDraft),
    Update {
        path: String,
        changes: EntryUpdate,
    },
    Forget {
        path: String,
    },
    Search {
        query: String,
        limit: Option<u64>,
    },
    Read {
        path: String,
        offset: Option<u64>,
        limit: Option<u64>,
    },
}

#[derive(Debug)]
pub(super) enum ArgumentError {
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
    pub(super) fn message(&self) -> String {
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

pub(super) fn parse_arguments(arguments: &str) -> Result<MemoryAction, ArgumentError> {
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
            limit: positive_number(&object, "limit")?,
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
