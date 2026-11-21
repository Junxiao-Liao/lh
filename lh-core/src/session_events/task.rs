//! The background-task vocabulary: identifiers, dispositions, states and the
//! live summary the frontend renders. Plain data, so the event feature stays
//! below the capability features; the task store and the bash tool mirror
//! these values rather than defining their own.

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as DeError};

use crate::store::{DatabaseError, valid_id};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TaskId(String);

impl TaskId {
    pub fn new(value: impl Into<String>) -> Result<Self, DatabaseError> {
        let value = value.into();
        if !valid_id(&value) {
            return Err(DatabaseError::InvalidId(value));
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn trusted(value: String) -> Self {
        debug_assert!(valid_id(&value));
        Self(value)
    }
}

impl Serialize for TaskId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for TaskId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(String::deserialize(deserializer)?).map_err(DeError::custom)
    }
}

/// How a recorded task runs. A foreground call that the user backgrounds
/// becomes a `Background` task; `Monitor` is the never-expected-to-exit
/// variant, displayed by description and exempt from stall notices.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskDisposition {
    Background,
    Monitor,
}

impl TaskDisposition {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Background => "background",
            Self::Monitor => "monitor",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "background" => Some(Self::Background),
            "monitor" => Some(Self::Monitor),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskState {
    Queued,
    Running,
    Completed,
    Failed,
    Interrupted,
    Unknown,
}

impl TaskState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Interrupted => "interrupted",
            Self::Unknown => "unknown",
        }
    }

    /// Whether a task in this state still owns a process or a queue slot.
    pub fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "queued" => Some(Self::Queued),
            "running" => Some(Self::Running),
            "completed" => Some(Self::Completed),
            "failed" => Some(Self::Failed),
            "interrupted" => Some(Self::Interrupted),
            "unknown" => Some(Self::Unknown),
            _ => None,
        }
    }
}

/// The live footer view of one task: enough to label and select it without
/// reading its output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskSummary {
    pub task_id: TaskId,
    pub label: String,
    pub disposition: TaskDisposition,
    pub state: TaskState,
    pub exit_code: Option<i32>,
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn task_ids_validate_and_round_trip() {
        let id = TaskId::new("task-7").unwrap();
        assert_eq!(id.as_str(), "task-7");
        assert!(TaskId::new("bad id").is_err());
        let payload = serde_json::to_string(&id).unwrap();
        assert_eq!(payload, "\"task-7\"");
        assert_eq!(serde_json::from_str::<TaskId>(&payload).unwrap(), id);
    }

    #[test]
    fn stored_values_are_protocol_words() {
        assert_eq!(
            serde_json::to_string(&TaskDisposition::Monitor).unwrap(),
            "\"monitor\""
        );
        assert_eq!(serde_json::to_string(&TaskState::Queued).unwrap(), "\"queued\"");
        assert!(serde_json::from_str::<TaskState>("\"exploded\"").is_err());
        assert!(TaskState::Running.is_active());
        assert!(TaskState::Queued.is_active());
        assert!(!TaskState::Completed.is_active());
        assert!(!TaskState::Interrupted.is_active());
    }
}