use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as DeError};

use crate::store::{DatabaseError, SessionId, TimestampMs, valid_id};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DynamicWorkflowRunId(String);

impl DynamicWorkflowRunId {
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

impl Serialize for DynamicWorkflowRunId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for DynamicWorkflowRunId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(String::deserialize(deserializer)?).map_err(DeError::custom)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DynamicWorkflowRunState {
    Running,
    Completed,
    Failed,
    Interrupted,
}

impl DynamicWorkflowRunState {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DynamicWorkflowAgentState {
    Queued,
    Running,
    Completed,
    Failed,
    Stopped,
    BudgetSpent,
    Interrupted,
}

impl DynamicWorkflowAgentState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Stopped => "stopped",
            Self::BudgetSpent => "budget_spent",
            Self::Interrupted => "interrupted",
        }
    }

    pub fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DynamicWorkflowSummary {
    pub run_id: DynamicWorkflowRunId,
    pub name: String,
    pub state: DynamicWorkflowRunState,
    pub phase: Option<String>,
    pub spent_tokens: u64,
    pub budget_tokens: Option<u64>,
    pub started_at: TimestampMs,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DynamicWorkflowAgentSummary {
    pub start_order: i64,
    pub label: String,
    pub phase: Option<String>,
    pub agent: String,
    pub model: Option<String>,
    pub child_session_id: Option<SessionId>,
    pub state: DynamicWorkflowAgentState,
    pub tokens: Option<u64>,
}
