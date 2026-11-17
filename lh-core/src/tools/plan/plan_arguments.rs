use rust_i18n::t;
use serde_json::Value;

use crate::session_plan::{PlanEntry, PlanEntryPriority, PlanEntryStatus};

use super::super::strings::{
    PLAN_ARGUMENTS_OBJECT, PLAN_CONTENT_STRING, PLAN_ENTRIES_ARRAY, PLAN_ENTRY_OBJECT,
    PLAN_PRIORITY_VALUE, PLAN_STATUS_VALUE, PLAN_UNKNOWN_KEY,
};

#[derive(Debug)]
pub enum ArgumentError {
    NotAnObject,
    MissingEntries,
    EntryNotAnObject,
    InvalidContent,
    InvalidStatus,
    InvalidPriority,
    UnknownKey { key: String },
}

impl ArgumentError {
    pub fn message(&self) -> String {
        match self {
            Self::NotAnObject => t!(PLAN_ARGUMENTS_OBJECT),
            Self::MissingEntries => t!(PLAN_ENTRIES_ARRAY),
            Self::EntryNotAnObject => t!(PLAN_ENTRY_OBJECT),
            Self::InvalidContent => t!(PLAN_CONTENT_STRING),
            Self::InvalidStatus => t!(PLAN_STATUS_VALUE),
            Self::InvalidPriority => t!(PLAN_PRIORITY_VALUE),
            Self::UnknownKey { key } => t!(PLAN_UNKNOWN_KEY, key = key.as_str()),
        }
        .to_string()
    }
}

pub fn parse_arguments(arguments: &str) -> Result<Vec<PlanEntry>, ArgumentError> {
    let Value::Object(object) = serde_json::from_str(arguments).unwrap_or(Value::Null) else {
        return Err(ArgumentError::NotAnObject);
    };
    for key in object.keys() {
        if key != "entries" {
            return Err(ArgumentError::UnknownKey { key: key.clone() });
        }
    }
    let Some(Value::Array(entries)) = object.get("entries") else {
        return Err(ArgumentError::MissingEntries);
    };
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn a_full_list_parses_with_protocol_values() {
        let entries = parse_arguments(
            r#"{"entries":[
                {"content":"survey","priority":"high","status":"completed"},
                {"content":"implement","status":"in_progress"},
                {"content":"verify","priority":"low","status":"pending"}
            ]}"#,
        )
        .unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].priority, PlanEntryPriority::High);
        assert_eq!(entries[0].status, PlanEntryStatus::Completed);
        assert_eq!(entries[1].priority, PlanEntryPriority::Medium);
        assert_eq!(entries[1].status, PlanEntryStatus::InProgress);
        assert_eq!(entries[2].priority, PlanEntryPriority::Low);
    }

    #[test]
    fn an_empty_list_clears_the_plan() {
        assert_eq!(parse_arguments(r#"{"entries":[]}"#).unwrap(), Vec::new());
    }

    #[test]
    fn malformed_arguments_are_refused_by_class() {
        assert!(matches!(
            parse_arguments("not json"),
            Err(ArgumentError::NotAnObject)
        ));
        assert!(matches!(
            parse_arguments("{}"),
            Err(ArgumentError::MissingEntries)
        ));
        assert!(matches!(
            parse_arguments(r#"{"entries":{},"extra":1}"#),
            Err(ArgumentError::UnknownKey { .. })
        ));
        assert!(matches!(
            parse_arguments(r#"{"entries":["x"]}"#),
            Err(ArgumentError::EntryNotAnObject)
        ));
        assert!(matches!(
            parse_arguments(r#"{"entries":[{"content":"","status":"pending"}]}"#),
            Err(ArgumentError::InvalidContent)
        ));
        assert!(matches!(
            parse_arguments(r#"{"entries":[{"content":"  ","status":"pending"}]}"#),
            Err(ArgumentError::InvalidContent)
        ));
        assert!(matches!(
            parse_arguments(r#"{"entries":[{"content":"x"}]}"#),
            Err(ArgumentError::InvalidStatus)
        ));
        assert!(matches!(
            parse_arguments(r#"{"entries":[{"content":"x","status":"done"}]}"#),
            Err(ArgumentError::InvalidStatus)
        ));
        assert!(matches!(
            parse_arguments(
                r#"{"entries":[{"content":"x","status":"pending","priority":"urgent"}]}"#
            ),
            Err(ArgumentError::InvalidPriority)
        ));
        assert!(matches!(
            parse_arguments(r#"{"entries":[{"content":"x","status":"pending","note":"y"}]}"#),
            Err(ArgumentError::UnknownKey { .. })
        ));
    }

    #[test]
    fn error_messages_come_from_the_catalog() {
        assert_eq!(
            ArgumentError::InvalidStatus.message(),
            "entry status must be pending, in_progress or completed"
        );
    }
}