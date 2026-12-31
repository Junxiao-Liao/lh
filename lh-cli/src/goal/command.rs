use std::time::Duration;

use lh_core::api::{
    session::{Goal, GoalStatus, SessionRunner, TurnLoopError},
    storage::TimestampMs,
};
use rust_i18n::t;

use crate::ui::format_tokens;

use super::strings::{
    CLEARED, CRITERIA, NONE, NOTE, NOTHING_TO_PAUSE, NOTHING_TO_RESUME, PAUSED, STATE, TOKENS,
    WITHOUT_PROGRESS,
};

pub enum GoalCommand {
    Show,
    Pause,
    Clear,
    Resume { note: String },
    Start { objective: String },
}

pub enum GoalAnswer {
    Shown(String),
    Refused(String),
    Prompt(String),
}

impl GoalCommand {
    pub fn parse(arguments: &str) -> Self {
        let arguments = arguments.trim();
        let (first, rest) = arguments
            .split_once(char::is_whitespace)
            .unwrap_or((arguments, ""));
        match (first, rest.trim()) {
            ("" | "status", "") => Self::Show,
            ("pause", "") => Self::Pause,
            ("clear", "") => Self::Clear,
            ("resume", note) => Self::Resume {
                note: note.to_owned(),
            },
            _ => Self::Start {
                objective: arguments.to_owned(),
            },
        }
    }

    pub const fn starts_a_turn(&self) -> bool {
        matches!(self, Self::Resume { .. } | Self::Start { .. })
    }

    pub async fn run(
        self,
        runner: &SessionRunner,
        now: TimestampMs,
    ) -> Result<GoalAnswer, TurnLoopError> {
        Ok(match self {
            Self::Show => GoalAnswer::Shown(
                runner
                    .goal()
                    .await?
                    .map_or_else(|| t!(NONE).to_string(), |goal| describe(&goal, now)),
            ),
            Self::Pause if runner.pause_goal(now).await? => {
                GoalAnswer::Shown(t!(PAUSED).to_string())
            }
            Self::Pause => GoalAnswer::Refused(t!(NOTHING_TO_PAUSE).to_string()),
            Self::Clear if runner.clear_goal(now).await? => {
                GoalAnswer::Shown(t!(CLEARED).to_string())
            }
            Self::Clear => GoalAnswer::Refused(t!(NONE).to_string()),
            Self::Resume { note } => runner.resume_goal(&note, now).await?.map_or_else(
                || GoalAnswer::Refused(t!(NOTHING_TO_RESUME).to_string()),
                GoalAnswer::Prompt,
            ),
            Self::Start { objective } => {
                GoalAnswer::Prompt(runner.start_goal(&objective, now).await?)
            }
        })
    }
}

fn describe(goal: &Goal, now: TimestampMs) -> String {
    let is_reached = goal.status == GoalStatus::Completed;
    let end = if goal.is_active() {
        now
    } else {
        goal.updated_at
    };
    let elapsed = Duration::from_millis(
        end.0
            .saturating_sub(goal.started_at.0)
            .max(0)
            .unsigned_abs(),
    );
    let without_progress = if goal.turns_without_progress > 0 && !is_reached {
        t!(
            WITHOUT_PROGRESS,
            turns = goal.turns_without_progress,
            max_turns = goal.limits.turns_without_progress
        )
        .to_string()
    } else {
        String::new()
    };
    let tokens = goal.stated_limits.tokens.map_or_else(String::new, |limit| {
        let shown = |tokens: i64| format_tokens(tokens.unsigned_abs());
        t!(
            TOKENS,
            used = shown(goal.used_tokens),
            max_tokens = shown(limit)
        )
        .to_string()
    });
    let state = t!(
        STATE,
        status = goal.status.as_str(),
        turn = goal.turns,
        max_turns = goal.limits.turns,
        time = crate::cli_ui::format_elapsed(elapsed),
        tokens = tokens,
        without_progress = without_progress
    )
    .to_string();
    let criteria = (!goal.criteria.is_empty())
        .then(|| t!(CRITERIA, criteria = goal.criteria.as_str()).to_string());
    let note = (!goal.progress_note.is_empty())
        .then(|| t!(NOTE, note = goal.progress_note.as_str()).to_string());
    [Some(state), Some(goal.objective.clone()), criteria, note]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n")
}
