use rust_i18n::t;
use serde_json::Value;

use super::strings::{
    WRITE_ARGUMENTS_OBJECT, WRITE_CONTENT_STRING, WRITE_PATH_STRING, WRITE_UNKNOWN_KEY,
};

pub struct WriteArguments {
    pub path: String,
    pub content: String,
}

#[derive(Debug)]
pub enum ArgumentError {
    NotAnObject,
    PathString,
    ContentString,
    UnknownKey(String),
}

impl ArgumentError {
    pub fn message(&self) -> String {
        match self {
            Self::NotAnObject => t!(WRITE_ARGUMENTS_OBJECT),
            Self::PathString => t!(WRITE_PATH_STRING),
            Self::ContentString => t!(WRITE_CONTENT_STRING),
            Self::UnknownKey(key) => t!(WRITE_UNKNOWN_KEY, key = key.as_str()),
        }
        .to_string()
    }
}

pub fn parse_arguments(arguments: &str) -> Result<WriteArguments, ArgumentError> {
    let Value::Object(object) = serde_json::from_str(arguments).unwrap_or(Value::Null) else {
        return Err(ArgumentError::NotAnObject);
    };
    for key in object.keys() {
        if !["path", "content"].contains(&key.as_str()) {
            return Err(ArgumentError::UnknownKey(key.clone()));
        }
    }
    let path = object
        .get("path")
        .and_then(Value::as_str)
        .filter(|path| !path.is_empty())
        .ok_or(ArgumentError::PathString)?
        .to_owned();
    let content = object
        .get("content")
        .and_then(Value::as_str)
        .ok_or(ArgumentError::ContentString)?
        .to_owned();
    Ok(WriteArguments { path, content })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn path_and_content_parse_and_empty_content_is_allowed() {
        let arguments = parse_arguments(r#"{"path":"a","content":""}"#).unwrap();
        assert_eq!(arguments.path, "a");
        assert_eq!(arguments.content, "");
    }

    #[test]
    fn invalid_arguments_are_refused() {
        assert!(parse_arguments("not json").is_err());
        assert!(parse_arguments(r#"{"path":"a"}"#).is_err());
        assert!(parse_arguments(r#"{"content":"x"}"#).is_err());
        assert!(parse_arguments(r#"{"path":"a","content":"x","extra":1}"#).is_err());
    }
}
