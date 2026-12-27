use crate::store::TimestampMs;

#[derive(Clone, Copy, Debug, PartialEq, Eq, toasty::Embed)]
pub enum GoalStatus {
    #[column(variant = "active")]
    Active,
    #[column(variant = "paused")]
    Paused,
    #[column(variant = "completed")]
    Completed,
    #[column(variant = "blocked")]
    Blocked,
}

impl GoalStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Blocked => "blocked",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GoalLimits {
    pub turns: i64,
    pub turns_without_progress: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Goal {
    pub objective: String,
    pub status: GoalStatus,
    pub criteria: String,
    pub progress_note: String,
    pub turns: i64,
    pub turns_without_progress: i64,
    pub limits: GoalLimits,
    pub started_at: TimestampMs,
    pub updated_at: TimestampMs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GoalStop {
    TurnLimit,
    NoProgress,
}

impl Goal {
    pub(crate) fn new(objective: &str, limits: GoalLimits, now: TimestampMs) -> Self {
        Self {
            objective: objective.to_owned(),
            status: GoalStatus::Active,
            criteria: String::new(),
            progress_note: String::new(),
            turns: 1,
            turns_without_progress: 0,
            limits,
            started_at: now,
            updated_at: now,
        }
    }

    pub fn is_active(&self) -> bool {
        self.status == GoalStatus::Active
    }

    pub fn can_be_resumed(&self) -> bool {
        matches!(self.status, GoalStatus::Paused | GoalStatus::Blocked)
    }

    pub(crate) fn paused(self) -> Self {
        Self {
            status: GoalStatus::Paused,
            ..self
        }
    }

    pub(crate) fn resumed(self, limits: GoalLimits) -> Self {
        Self {
            status: GoalStatus::Active,
            turns: 1,
            turns_without_progress: 0,
            limits,
            ..self
        }
    }

    pub(crate) fn after_turn(self, made_progress: bool) -> (Self, Option<GoalStop>) {
        let turns_without_progress = if made_progress {
            0
        } else {
            self.turns_without_progress + 1
        };
        let stop = if turns_without_progress >= self.limits.turns_without_progress {
            Some(GoalStop::NoProgress)
        } else if self.turns >= self.limits.turns {
            Some(GoalStop::TurnLimit)
        } else {
            None
        };
        let counted = Self {
            turns_without_progress,
            ..self
        };
        match stop {
            Some(_) => (counted.paused(), stop),
            None => (
                Self {
                    turns: counted.turns + 1,
                    ..counted
                },
                None,
            ),
        }
    }
}
