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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatedGoalLimits {
    pub turns: Option<i64>,
    pub tokens: Option<i64>,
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
    pub stated_limits: StatedGoalLimits,
    pub used_tokens: i64,
    pub tokens_counted_since: TimestampMs,
    pub started_at: TimestampMs,
    pub updated_at: TimestampMs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GoalStop {
    TurnLimit,
    TokenLimit,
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
            stated_limits: StatedGoalLimits::default(),
            used_tokens: 0,
            tokens_counted_since: now,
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

    pub(crate) fn with_stated_limits(
        self,
        stated: StatedGoalLimits,
        configured: GoalLimits,
        now: TimestampMs,
    ) -> Self {
        let tokens_counted_since = match self.stated_limits.tokens {
            Some(_) => self.tokens_counted_since,
            None => now,
        };
        let stated_limits = StatedGoalLimits {
            turns: stated.turns.or(self.stated_limits.turns),
            tokens: stated.tokens.or(self.stated_limits.tokens),
        };
        Self {
            limits: GoalLimits {
                turns: allowed_turns(stated_limits, configured),
                ..self.limits
            },
            stated_limits,
            tokens_counted_since,
            ..self
        }
    }

    pub(crate) fn resumed(self, configured: GoalLimits, now: TimestampMs) -> Self {
        Self {
            status: GoalStatus::Active,
            turns: 1,
            turns_without_progress: 0,
            limits: GoalLimits {
                turns: allowed_turns(self.stated_limits, configured),
                ..configured
            },
            used_tokens: 0,
            tokens_counted_since: now,
            ..self
        }
    }

    pub(crate) fn after_turn(
        self,
        made_progress: bool,
        used_tokens: i64,
    ) -> (Self, Option<GoalStop>) {
        let turns_without_progress = if made_progress {
            0
        } else {
            self.turns_without_progress + 1
        };
        let stop = if turns_without_progress >= self.limits.turns_without_progress {
            Some(GoalStop::NoProgress)
        } else if self
            .stated_limits
            .tokens
            .is_some_and(|limit| used_tokens >= limit)
        {
            Some(GoalStop::TokenLimit)
        } else if self.turns >= self.limits.turns {
            Some(GoalStop::TurnLimit)
        } else {
            None
        };
        let counted = Self {
            turns_without_progress,
            used_tokens,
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

fn allowed_turns(stated: StatedGoalLimits, configured: GoalLimits) -> i64 {
    stated
        .turns
        .map_or(configured.turns, |turns| turns.min(configured.turns))
}

pub(crate) fn limits_text(goal: &Goal) -> String {
    let turns = format!("{} turns", goal.limits.turns);
    match goal.stated_limits.tokens {
        Some(tokens) => format!("{turns}, {tokens} tokens"),
        None => turns,
    }
}
