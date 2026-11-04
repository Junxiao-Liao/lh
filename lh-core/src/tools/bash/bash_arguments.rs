use rust_i18n::t;
use serde_json::Value;

use super::super::strings::{BASH_ARGUMENTS_OBJECT, BASH_COMMAND_STRING, BASH_TIMEOUT_SECONDS};

pub struct BashArguments {
    pub command: String,
    pub timeout_seconds: Option<u64>,
}

#[derive(Debug)]
pub enum ArgumentError {
    NotAnObject,
    MissingCommand,
    InvalidTimeout,
}

impl ArgumentError {
    pub fn message(&self) -> String {
        match self {
            Self::NotAnObject => t!(BASH_ARGUMENTS_OBJECT),
            Self::MissingCommand => t!(BASH_COMMAND_STRING),
            Self::InvalidTimeout => t!(BASH_TIMEOUT_SECONDS),
        }
        .to_string()
    }
}

pub fn parse_arguments(arguments: &str) -> Result<BashArguments, ArgumentError> {
    let Value::Object(object) = serde_json::from_str(arguments).unwrap_or(Value::Null) else {
        return Err(ArgumentError::NotAnObject);
    };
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
    Ok(BashArguments {
        command,
        timeout_seconds,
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
    fn error_messages_come_from_the_catalog() {
        assert_eq!(
            ArgumentError::MissingCommand.message(),
            "command must be a non-empty string"
        );
    }
}
