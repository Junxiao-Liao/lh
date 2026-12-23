use rust_i18n::t;
use serde_json::Value;

use super::strings::{
    READ_ARGUMENTS_OBJECT, READ_LIMIT_POSITIVE, READ_OFFSET_POSITIVE, READ_PATH_STRING,
    READ_UNKNOWN_KEY,
};

pub(super) struct ReadArguments {
    pub path: String,
    pub offset: Option<u64>,
    pub limit: Option<u64>,
}

#[derive(Debug)]
pub(super) enum ArgumentError {
    NotAnObject,
    PathString,
    OffsetPositive,
    LimitPositive,
    UnknownKey(String),
}

impl ArgumentError {
    pub(super) fn message(&self) -> String {
        match self {
            Self::NotAnObject => t!(READ_ARGUMENTS_OBJECT),
            Self::PathString => t!(READ_PATH_STRING),
            Self::OffsetPositive => t!(READ_OFFSET_POSITIVE),
            Self::LimitPositive => t!(READ_LIMIT_POSITIVE),
            Self::UnknownKey(key) => t!(READ_UNKNOWN_KEY, key = key.as_str()),
        }
        .to_string()
    }
}

pub(super) fn parse_arguments(arguments: &str) -> Result<ReadArguments, ArgumentError> {
    let Value::Object(object) = serde_json::from_str(arguments).unwrap_or(Value::Null) else {
        return Err(ArgumentError::NotAnObject);
    };
    for key in object.keys() {
        if !["path", "offset", "limit"].contains(&key.as_str()) {
            return Err(ArgumentError::UnknownKey(key.clone()));
        }
    }
    let path = object
        .get("path")
        .and_then(Value::as_str)
        .filter(|path| !path.is_empty())
        .ok_or(ArgumentError::PathString)?
        .to_owned();
    let offset = positive_number(object.get("offset"), ArgumentError::OffsetPositive)?;
    let limit = positive_number(object.get("limit"), ArgumentError::LimitPositive)?;
    Ok(ReadArguments {
        path,
        offset,
        limit,
    })
}

fn positive_number(
    value: Option<&Value>,
    error: ArgumentError,
) -> Result<Option<u64>, ArgumentError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(value) => Ok(Some(
            value.as_u64().filter(|number| *number > 0).ok_or(error)?,
        )),
    }
}
