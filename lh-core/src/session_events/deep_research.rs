use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as DeError};

use crate::store::{DatabaseError, valid_id};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DeepResearchRunId(String);

impl DeepResearchRunId {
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

impl Serialize for DeepResearchRunId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for DeepResearchRunId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(String::deserialize(deserializer)?).map_err(DeError::custom)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeepResearchDepth {
    Quick,
    Standard,
    Deep,
    VeryDeep,
}

impl DeepResearchDepth {
    pub const ALL: [Self; 4] = [Self::Quick, Self::Standard, Self::Deep, Self::VeryDeep];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Quick => "quick",
            Self::Standard => "standard",
            Self::Deep => "deep",
            Self::VeryDeep => "very_deep",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "quick" => Some(Self::Quick),
            "standard" => Some(Self::Standard),
            "deep" => Some(Self::Deep),
            "very_deep" | "very-deep" | "very deep" => Some(Self::VeryDeep),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeepResearchRunState {
    Running,
    Completed,
    Interrupted,
    Failed,
}

impl DeepResearchRunState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Interrupted => "interrupted",
            Self::Failed => "failed",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "running" => Some(Self::Running),
            "completed" => Some(Self::Completed),
            "interrupted" => Some(Self::Interrupted),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    AnsweredGaps,
    BudgetExhausted,
    DiminishingReturns,
    FailedAttempts,
    Unanswerable,
    Interrupted,
}

impl StopReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AnsweredGaps => "answered_gaps",
            Self::BudgetExhausted => "budget_exhausted",
            Self::DiminishingReturns => "diminishing_returns",
            Self::FailedAttempts => "failed_attempts",
            Self::Unanswerable => "unanswerable",
            Self::Interrupted => "interrupted",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "answered_gaps" => Some(Self::AnsweredGaps),
            "budget_exhausted" => Some(Self::BudgetExhausted),
            "diminishing_returns" => Some(Self::DiminishingReturns),
            "failed_attempts" => Some(Self::FailedAttempts),
            "unanswerable" => Some(Self::Unanswerable),
            "interrupted" => Some(Self::Interrupted),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeepResearchSummary {
    pub run_id: DeepResearchRunId,
    pub question: String,
    pub depth: DeepResearchDepth,
    pub state: DeepResearchRunState,
    pub stop_reason: Option<StopReason>,
    pub phase: Option<String>,
    pub round: u32,
    pub tokens_spent: u64,
    pub token_budget: u64,
    pub passages_retained: usize,
}
