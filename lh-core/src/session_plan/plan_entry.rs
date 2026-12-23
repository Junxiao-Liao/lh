use super::error::SessionPlanError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, toasty::Embed)]
pub enum PlanEntryPriority {
    #[column(variant = "high")]
    High,
    #[column(variant = "medium")]
    Medium,
    #[column(variant = "low")]
    Low,
}

impl PlanEntryPriority {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "high" => Some(Self::High),
            "medium" => Some(Self::Medium),
            "low" => Some(Self::Low),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, toasty::Embed)]
pub enum PlanEntryStatus {
    #[column(variant = "pending")]
    Pending,
    #[column(variant = "in_progress")]
    InProgress,
    #[column(variant = "completed")]
    Completed,
}

impl PlanEntryStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "in_progress" => Some(Self::InProgress),
            "completed" => Some(Self::Completed),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanEntry {
    pub content: String,
    pub priority: PlanEntryPriority,
    pub status: PlanEntryStatus,
}

pub(super) fn validate(entries: &[PlanEntry]) -> Result<(), SessionPlanError> {
    for (position, entry) in entries.iter().enumerate() {
        if entry.content.trim().is_empty() {
            return Err(SessionPlanError::EmptyContent { position });
        }
    }
    Ok(())
}
