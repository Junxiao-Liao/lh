use rust_i18n::t;
use serde_json::Value;

use super::super::strings::{
    BASH_ACTION_VALUE, BASH_ARGUMENTS_OBJECT, BASH_COMMAND_STRING, BASH_CURSOR_NUMBER,
    BASH_DESCRIPTION_STRING, BASH_DISPOSITION_VALUE, BASH_TASK_ID_STRING, BASH_TIMEOUT_SECONDS,
};

/// How the model asks a command to run. `Foreground` blocks the tool call;
/// `Background` and `Monitor` return a task immediately.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunDisposition {
    Foreground,
    Background,
    Monitor,
}

impl RunDisposition {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "foreground" => Some(Self::Foreground),
            "background" => Some(Self::Background),
            "monitor" => Some(Self::Monitor),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BashAction {
    Run,
    Query,
}

pub struct BashArguments {
    pub action: BashAction,
    pub command: String,
    pub timeout_seconds: Option<u64>,
    pub disposition: RunDisposition,
    pub description: Option<String>,
    pub task_id: Option<String>,
    pub cursor: Option<u64>,
}

#[derive(Debug)]
pub enum ArgumentError {
    NotAnObject,
    MissingCommand,
    InvalidTimeout,
    InvalidDisposition,
    InvalidAction,
    InvalidDescription,
    MissingTaskId,
    InvalidCursor,
}

impl ArgumentError {
    pub fn message(&self) -> String {
        match self {
            Self::NotAnObject => t!(BASH_ARGUMENTS_OBJECT),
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

pub fn parse_arguments(arguments: &str) -> Result<BashArguments, ArgumentError> {
    let Value::Object(object) = serde_json::from_str(arguments).unwrap_or(Value::Null) else {
        return Err(ArgumentError::NotAnObject);
    };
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn command_and_timeout_parse() {
        let arguments = parse_arguments(r#"{"command":"cargo test","timeout":30}"#).unwrap();
        assert_eq!(arguments.command, "cargo test");
        assert_eq!(arguments.timeout_seconds, Some(30));
        assert_eq!(arguments.action, BashAction::Run);
        assert_eq!(arguments.disposition, RunDisposition::Foreground);
    }

    #[test]
    fn timeout_is_optional() {
        let arguments = parse_arguments(r#"{"command":"ls"}"#).unwrap();
        assert_eq!(arguments.command, "ls");
        assert_eq!(arguments.timeout_seconds, None);
    }

    #[test]
    fn a_non_object_argument_is_refused() {
        assert!(matches!(
            parse_arguments("not json"),
            Err(ArgumentError::NotAnObject)
        ));
        assert!(matches!(
            parse_arguments(r#"["ls"]"#),
            Err(ArgumentError::NotAnObject)
        ));
    }

    #[test]
    fn a_missing_or_empty_command_is_refused() {
        assert!(matches!(
            parse_arguments(r#"{"command":""}"#),
            Err(ArgumentError::MissingCommand)
        ));
        assert!(matches!(
            parse_arguments("{}"),
            Err(ArgumentError::MissingCommand)
        ));
        assert!(matches!(
            parse_arguments(r#"{"command":5}"#),
            Err(ArgumentError::MissingCommand)
        ));
    }

    #[test]
    fn a_non_positive_timeout_is_refused() {
        assert!(matches!(
            parse_arguments(r#"{"command":"ls","timeout":0}"#),
            Err(ArgumentError::InvalidTimeout)
        ));
        assert!(matches!(
            parse_arguments(r#"{"command":"ls","timeout":"soon"}"#),
            Err(ArgumentError::InvalidTimeout)
        ));
    }

    #[test]
    fn dispositions_parse_and_an_unknown_one_is_refused() {
        let background =
            parse_arguments(r#"{"command":"make","disposition":"background"}"#).unwrap();
        assert_eq!(background.disposition, RunDisposition::Background);
        let monitor = parse_arguments(
            r#"{"command":"npm run dev","disposition":"monitor","description":"dev server"}"#,
        )
        .unwrap();
        assert_eq!(monitor.disposition, RunDisposition::Monitor);
        assert_eq!(monitor.description.as_deref(), Some("dev server"));
        assert!(matches!(
            parse_arguments(r#"{"command":"ls","disposition":"sideways"}"#),
            Err(ArgumentError::InvalidDisposition)
        ));
        assert!(matches!(
            parse_arguments(r#"{"command":"ls","description":""}"#),
            Err(ArgumentError::InvalidDescription)
        ));
    }

    #[test]
    fn a_query_needs_a_task_id_and_accepts_a_cursor() {
        let query =
            parse_arguments(r#"{"action":"query","task_id":"task-7","cursor":12}"#).unwrap();
        assert_eq!(query.action, BashAction::Query);
        assert_eq!(query.task_id.as_deref(), Some("task-7"));
        assert_eq!(query.cursor, Some(12));
        assert!(matches!(
            parse_arguments(r#"{"action":"query"}"#),
            Err(ArgumentError::MissingTaskId)
        ));
        assert!(matches!(
            parse_arguments(r#"{"action":"query","task_id":"task-7","cursor":-1}"#),
            Err(ArgumentError::InvalidCursor)
        ));
        assert!(matches!(
            parse_arguments(r#"{"action":"explode","command":"ls"}"#),
            Err(ArgumentError::InvalidAction)
        ));
    }

    #[test]
    fn error_messages_come_from_the_catalog() {
        assert_eq!(
            ArgumentError::MissingCommand.message(),
            "command must be a non-empty string"
        );
    }
}