use rust_i18n::t;
use serde_json::{Map, Value};

use super::strings::{ARGUMENTS_OBJECT, NOTE_MISSING, STATUS_VALUE, TEXT_VALUE, UNKNOWN_KEY};
use crate::session_goal::{Goal, GoalStatus};

const KEYS: [&str; 3] = ["status", "criteria", "progress_note"];

pub(super) struct GoalChanges {
    pub(super) status: GoalStatus,
    criteria: Option<String>,
    progress_note: Option<String>,
}

impl GoalChanges {
    pub(super) fn parse(arguments: &str) -> Result<Self, String> {
        let Value::Object(object) = serde_json::from_str(arguments).unwrap_or(Value::Null) else {
            return Err(t!(ARGUMENTS_OBJECT).to_string());
        };
        if let Some(key) = object.keys().find(|key| !KEYS.contains(&key.as_str())) {
            return Err(t!(UNKNOWN_KEY, key = key.as_str()).to_string());
        }
        let status = match object.get("status").and_then(Value::as_str) {
            Some("active") => GoalStatus::Active,
            Some("completed") => GoalStatus::Completed,
            Some("blocked") => GoalStatus::Blocked,
            _ => return Err(t!(STATUS_VALUE).to_string()),
        };
        let criteria = text_of(&object, "criteria")?;
        let progress_note = text_of(&object, "progress_note")?;
        if status != GoalStatus::Active && progress_note.is_none() {
            return Err(t!(NOTE_MISSING).to_string());
        }
        Ok(Self {
            status,
            criteria,
            progress_note,
        })
    }

    pub(super) fn applied_to(self, goal: Goal) -> Goal {
        Goal {
            status: self.status,
            criteria: self.criteria.unwrap_or(goal.criteria),
            progress_note: self.progress_note.unwrap_or(goal.progress_note),
            ..goal
        }
    }
}

fn text_of(object: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => {
            Ok(Some(text.trim().to_owned()).filter(|text| !text.is_empty()))
        }
        Some(_) => Err(t!(TEXT_VALUE, key = key).to_string()),
    }
}
