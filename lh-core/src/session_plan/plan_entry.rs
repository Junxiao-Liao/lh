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

/// One entry of the session plan. The vocabulary matches ACP's plan entries,
/// so the wire mapping is a projection, not a translation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanEntry {
    pub content: String,
    pub priority: PlanEntryPriority,
    pub status: PlanEntryStatus,
}

pub fn validate(entries: &[PlanEntry]) -> Result<(), SessionPlanError> {
    for (position, entry) in entries.iter().enumerate() {
        if entry.content.trim().is_empty() {
            return Err(SessionPlanError::EmptyContent { position });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn entry(content: &str) -> PlanEntry {
        PlanEntry {
            content: content.to_owned(),
            priority: PlanEntryPriority::Medium,
            status: PlanEntryStatus::Pending,
        }
    }

    #[test]
    fn status_and_priority_round_trip_their_protocol_values() {
        for status in [
            PlanEntryStatus::Pending,
            PlanEntryStatus::InProgress,
            PlanEntryStatus::Completed,
        ] {
            assert_eq!(PlanEntryStatus::parse(status.as_str()), Some(status));
        }
        for priority in [
            PlanEntryPriority::High,
            PlanEntryPriority::Medium,
            PlanEntryPriority::Low,
        ] {
            assert_eq!(PlanEntryPriority::parse(priority.as_str()), Some(priority));
        }
        assert_eq!(PlanEntryStatus::parse("done"), None);
        assert_eq!(PlanEntryPriority::parse("urgent"), None);
    }

    #[test]
    fn empty_or_whitespace_content_is_refused() {
        assert!(validate(&[entry("survey the code")]).is_ok());
        assert!(matches!(
            validate(&[entry("ok"), entry("")]),
            Err(SessionPlanError::EmptyContent { position: 1 })
        ));
        assert!(matches!(
            validate(&[entry("   ")]),
            Err(SessionPlanError::EmptyContent { position: 0 })
        ));
        assert!(validate(&[]).is_ok());
    }
}