use rust_i18n::t;
use serde_json::{Map, Value};

use super::strings::{
    ARGUMENTS_OBJECT, CRITERIA_MISSING, NOTE_MISSING, NUMBER_VALUE, OBJECTIVE_EMPTY, START_STATUS,
    STATUS_VALUE, TEXT_VALUE, UNKNOWN_KEY,
};
use crate::{
    session_goal::{Goal, GoalLimits, GoalStatus, StatedGoalLimits},
    store::TimestampMs,
};

const KEYS: [&str; 6] = [
    "status",
    "objective",
    "criteria",
    "progress_note",
    "max_turns",
    "max_tokens",
];

pub(super) enum GoalRequest {
    Start(NewGoal),
    Update(GoalChanges),
}

pub(super) struct NewGoal {
    objective: String,
    criteria: String,
    progress_note: String,
    pub(super) limits: StatedGoalLimits,
}

impl NewGoal {
    pub(super) fn started(&self, limits: GoalLimits, now: TimestampMs) -> Goal {
        Goal {
            criteria: self.criteria.clone(),
            progress_note: self.progress_note.clone(),
            ..Goal::new(&self.objective, limits, now)
        }
        .with_stated_limits(self.limits, limits, now)
    }
}

pub(super) struct GoalChanges {
    pub(super) status: GoalStatus,
    criteria: Option<String>,
    progress_note: Option<String>,
    pub(super) limits: StatedGoalLimits,
}

impl GoalRequest {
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
        let limits = StatedGoalLimits {
            turns: positive_number_of(&object, "max_turns")?,
            tokens: positive_number_of(&object, "max_tokens")?,
        };
        if object
            .get("objective")
            .is_some_and(|value| !value.is_null())
        {
            if status != GoalStatus::Active {
                return Err(t!(START_STATUS).to_string());
            }
            return Ok(Self::Start(NewGoal {
                objective: text_of(&object, "objective")?
                    .ok_or_else(|| t!(OBJECTIVE_EMPTY).to_string())?,
                criteria: criteria.ok_or_else(|| t!(CRITERIA_MISSING).to_string())?,
                progress_note: progress_note.unwrap_or_default(),
                limits,
            }));
        }
        if status != GoalStatus::Active && progress_note.is_none() {
            return Err(t!(NOTE_MISSING).to_string());
        }
        Ok(Self::Update(GoalChanges {
            status,
            criteria,
            progress_note,
            limits,
        }))
    }
}

impl GoalChanges {
    pub(super) fn applied_to(self, goal: Goal, configured: GoalLimits, now: TimestampMs) -> Goal {
        let goal = if self.limits == StatedGoalLimits::default() {
            goal
        } else {
            goal.with_stated_limits(self.limits, configured, now)
        };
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

fn positive_number_of(object: &Map<String, Value>, key: &str) -> Result<Option<i64>, String> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_i64()
            .filter(|number| *number > 0)
            .map(Some)
            .ok_or_else(|| t!(NUMBER_VALUE, key = key).to_string()),
    }
}
