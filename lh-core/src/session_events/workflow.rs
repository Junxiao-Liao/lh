//! The workflow-run vocabulary: the run identifier, lifecycle states and the
//! live summary the frontend renders. Plain data below the capability
//! features; the workflow store and engine mirror these values.

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as DeError};

use crate::store::{DatabaseError, valid_id};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct WorkflowRunId(String);

impl WorkflowRunId {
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

}

impl Serialize for WorkflowRunId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for WorkflowRunId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(String::deserialize(deserializer)?).map_err(DeError::custom)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkflowRunState {
    Running,
    Completed,
    Failed,
    Interrupted,
}

impl WorkflowRunState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Interrupted => "interrupted",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "running" => Some(Self::Running),
            "completed" => Some(Self::Completed),
            "failed" => Some(Self::Failed),
            "interrupted" => Some(Self::Interrupted),
            _ => None,
        }
    }
}

/// The live view of one workflow run: its name, state and current phase
/// heading, enough for the progress view without reading child records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowSummary {
    pub run_id: WorkflowRunId,
    pub name: String,
    pub state: WorkflowRunState,
    pub phase: Option<String>,
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn run_ids_validate_and_round_trip() {
        let id = WorkflowRunId::new("wf-3").unwrap();
        assert_eq!(id.as_str(), "wf-3");
        assert!(WorkflowRunId::new("bad id").is_err());
        let payload = serde_json::to_string(&id).unwrap();
        assert_eq!(serde_json::from_str::<WorkflowRunId>(&payload).unwrap(), id);
    }

    #[test]
    fn stored_values_are_protocol_words() {
        assert_eq!(
            serde_json::to_string(&WorkflowRunState::Interrupted).unwrap(),
            "\"interrupted\""
        );
        assert!(serde_json::from_str::<WorkflowRunState>("\"exploded\"").is_err());
    }
}