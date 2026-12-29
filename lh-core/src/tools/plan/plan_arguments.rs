use rust_i18n::t;
use serde_json::Value;

use crate::session_plan::{PlanEntry, PlanEntryPriority, PlanEntryStatus};

use super::super::array_argument::{TextInsteadOfArray, array_argument};
use super::super::strings::{
    PLAN_ARGUMENTS_OBJECT, PLAN_CONTENT_STRING, PLAN_ENTRIES_ARRAY, PLAN_ENTRY_OBJECT,
    PLAN_PRIORITY_VALUE, PLAN_STATUS_VALUE, PLAN_UNKNOWN_KEY,
};

#[derive(Debug)]
pub(super) enum ArgumentError {
    NotAnObject,
    MissingEntries,
    EntryNotAnObject,
    InvalidContent,
    InvalidStatus,
    InvalidPriority,
    UnknownKey { key: String },
    TextInsteadOfArray(TextInsteadOfArray),
}

impl From<TextInsteadOfArray> for ArgumentError {
    fn from(problem: TextInsteadOfArray) -> Self {
        Self::TextInsteadOfArray(problem)
    }
}

impl ArgumentError {
    pub(super) fn message(&self) -> String {
        match self {
            Self::NotAnObject => t!(PLAN_ARGUMENTS_OBJECT),
            Self::MissingEntries => t!(PLAN_ENTRIES_ARRAY),
            Self::EntryNotAnObject => t!(PLAN_ENTRY_OBJECT),
            Self::InvalidContent => t!(PLAN_CONTENT_STRING),
            Self::InvalidStatus => t!(PLAN_STATUS_VALUE),
            Self::InvalidPriority => t!(PLAN_PRIORITY_VALUE),
            Self::UnknownKey { key } => t!(PLAN_UNKNOWN_KEY, key = key.as_str()),
            Self::TextInsteadOfArray(problem) => problem.message().into(),
        }
        .to_string()
    }
}

pub(super) fn parse_arguments(arguments: &str) -> Result<Vec<PlanEntry>, ArgumentError> {
    let Value::Object(object) = serde_json::from_str(arguments).unwrap_or(Value::Null) else {
        return Err(ArgumentError::NotAnObject);
    };
    for key in object.keys() {
        if key != "entries" {
            return Err(ArgumentError::UnknownKey { key: key.clone() });
        }
    }
    let entries = array_argument(&object, "entries")?.ok_or(ArgumentError::MissingEntries)?;
    entries.iter().map(parse_entry).collect()
}

fn parse_entry(value: &Value) -> Result<PlanEntry, ArgumentError> {
    let Value::Object(object) = value else {
        return Err(ArgumentError::EntryNotAnObject);
    };
    for key in object.keys() {
        if !matches!(key.as_str(), "content" | "priority" | "status") {
            return Err(ArgumentError::UnknownKey { key: key.clone() });
        }
    }
    let content = object
        .get("content")
        .and_then(Value::as_str)
        .filter(|content| !content.trim().is_empty())
        .ok_or(ArgumentError::InvalidContent)?
        .to_owned();
    let status = object
        .get("status")
        .and_then(Value::as_str)
        .and_then(PlanEntryStatus::parse)
        .ok_or(ArgumentError::InvalidStatus)?;
    let priority = match object.get("priority") {
        None | Some(Value::Null) => PlanEntryPriority::Medium,
        Some(value) => value
            .as_str()
            .and_then(PlanEntryPriority::parse)
            .ok_or(ArgumentError::InvalidPriority)?,
    };
    Ok(PlanEntry {
        content,
        priority,
        status,
    })
}
