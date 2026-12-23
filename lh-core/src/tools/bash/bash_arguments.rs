use rust_i18n::t;
use serde_json::Value;

use super::super::strings::{
    BASH_ACTION_VALUE, BASH_ARGUMENTS_OBJECT, BASH_COMMAND_STRING, BASH_CURSOR_NUMBER,
    BASH_DESCRIPTION_STRING, BASH_DISPOSITION_VALUE, BASH_TASK_ID_STRING, BASH_TIMEOUT_SECONDS,
    BASH_UNKNOWN_KEYS,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RunDisposition {
    Foreground,
    Background,
    Monitor,
}

impl RunDisposition {
    pub(super) fn parse(text: &str) -> Option<Self> {
        match text {
            "foreground" => Some(Self::Foreground),
            "background" => Some(Self::Background),
            "monitor" => Some(Self::Monitor),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BashAction {
    Run,
    Query,
}

pub(super) struct BashArguments {
    pub action: BashAction,
    pub command: String,
    pub timeout_seconds: Option<u64>,
    pub disposition: RunDisposition,
    pub description: Option<String>,
    pub task_id: Option<String>,
    pub cursor: Option<u64>,
}

#[derive(Debug)]
pub(super) enum ArgumentError {
    NotAnObject,
    UnknownKeys(Vec<String>),
    MissingCommand,
    InvalidTimeout,
    InvalidDisposition,
    InvalidAction,
    InvalidDescription,
    MissingTaskId,
    InvalidCursor,
}

impl ArgumentError {
    pub(super) fn message(&self) -> String {
        match self {
            Self::NotAnObject => t!(BASH_ARGUMENTS_OBJECT),
            Self::UnknownKeys(keys) => t!(
                BASH_UNKNOWN_KEYS,
                keys = keys.join(", ").as_str(),
                allowed = ALLOWED_KEYS.join(", ").as_str()
            ),
            Self::MissingCommand => t!(BASH_COMMAND_STRING),
            Self::InvalidTimeout => t!(BASH_TIMEOUT_SECONDS),
            Self::InvalidDisposition => t!(BASH_DISPOSITION_VALUE),
            Self::InvalidAction => t!(BASH_ACTION_VALUE),
            Self::InvalidDescription => t!(BASH_DESCRIPTION_STRING),
            Self::MissingTaskId => t!(BASH_TASK_ID_STRING),
            Self::InvalidCursor => t!(BASH_CURSOR_NUMBER),
        }
        .to_string()
    }
}

pub(super) const ALLOWED_KEYS: [&str; 7] = [
    "action",
    "command",
    "cursor",
    "description",
    "disposition",
    "task_id",
    "timeout",
];

pub(super) fn parse_arguments(arguments: &str) -> Result<BashArguments, ArgumentError> {
    let Value::Object(object) = serde_json::from_str(arguments).unwrap_or(Value::Null) else {
        return Err(ArgumentError::NotAnObject);
    };
    let mut unknown: Vec<String> = object
        .keys()
        .filter(|key| !ALLOWED_KEYS.contains(&key.as_str()))
        .cloned()
        .collect();
    if !unknown.is_empty() {
        unknown.sort();
        return Err(ArgumentError::UnknownKeys(unknown));
    }
    let action = match object.get("action") {
        None | Some(Value::Null) => BashAction::Run,
        Some(Value::String(text)) if text == "run" => BashAction::Run,
        Some(Value::String(text)) if text == "query" => BashAction::Query,
        _ => return Err(ArgumentError::InvalidAction),
    };
    let task_id = match object.get("task_id") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_str()
                .filter(|id| !id.is_empty())
                .ok_or(ArgumentError::MissingTaskId)?
                .to_owned(),
        ),
    };
    let cursor = match object.get("cursor") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_u64().ok_or(ArgumentError::InvalidCursor)?),
    };
    if action == BashAction::Query {
        if task_id.is_none() {
            return Err(ArgumentError::MissingTaskId);
        }
        return Ok(BashArguments {
            action,
            command: String::new(),
            timeout_seconds: None,
            disposition: RunDisposition::Foreground,
            description: None,
            task_id,
            cursor,
        });
    }
    let command = object
        .get("command")
        .and_then(Value::as_str)
        .filter(|command| !command.is_empty())
        .ok_or(ArgumentError::MissingCommand)?
        .to_owned();
    let timeout_seconds = match object.get("timeout") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_u64()
                .filter(|seconds| *seconds > 0)
                .ok_or(ArgumentError::InvalidTimeout)?,
        ),
    };
    let disposition = match object.get("disposition") {
        None | Some(Value::Null) => RunDisposition::Foreground,
        Some(value) => value
            .as_str()
            .and_then(RunDisposition::parse)
            .ok_or(ArgumentError::InvalidDisposition)?,
    };
    let description = match object.get("description") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_str()
                .filter(|text| !text.is_empty())
                .ok_or(ArgumentError::InvalidDescription)?
                .to_owned(),
        ),
    };
    Ok(BashArguments {
        action,
        command,
        timeout_seconds,
        disposition,
        description,
        task_id,
        cursor,
    })
}
