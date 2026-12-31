use std::time::Duration;

use rust_i18n::t;

use crate::{
    entry_tree::EntryKind,
    prompts::{prompt_text, render_template},
    session::{
        ensure_title,
        turn_loop::{
            completed_turn::CompletedTurn,
            engine::SessionEngine,
            error::TurnLoopError,
            runner::SessionRunner,
            strings::{
                GOAL_BLOCKED, GOAL_COMPLETED, GOAL_PAUSED_INTERRUPTED, GOAL_PAUSED_NO_PROGRESS,
                GOAL_PAUSED_TOKEN_LIMIT, GOAL_PAUSED_TURN_FAILED, GOAL_PAUSED_TURN_LIMIT,
            },
            submit::admit_input,
        },
    },
    session_debug_log::DebugEventKind,
    session_events::{RequestKind, SessionEvent},
    session_goal::{Goal, GoalStatus, GoalStop, SessionGoals, goal_limits, limits_text},
    store::{DatabaseError, TimestampMs},
    tools::{GET_GOAL, results::payload_tool_result},
};

const START: &str = include_str!("../../../../prompts/goal/start.md");
const CONTINUE: &str = include_str!("../../../../prompts/goal/continue.md");
const RESUME: &str = include_str!("../../../../prompts/goal/resume.md");
const TIME_BETWEEN_LOOKS_AT_SUBAGENTS: Duration = Duration::from_millis(250);

#[derive(Clone, Copy)]
pub(in crate::session::turn_loop) enum PauseReason {
    Interrupted,
    TurnFailed,
}

impl SessionRunner {
    pub async fn goal(&self) -> Result<Option<Goal>, TurnLoopError> {
        goals(&self.engine)
            .current()
            .await
            .map_err(TurnLoopError::Goal)
    }

    pub async fn start_goal(
        &self,
        objective: &str,
        now: TimestampMs,
    ) -> Result<String, TurnLoopError> {
        let goal = Goal::new(
            objective,
            goal_limits(&self.engine.configuration.get()),
            now,
        );
        ensure_title(&self.engine.session, Some(objective), now)
            .await
            .map_err(TurnLoopError::Session)?;
        let prompt = goal_prompt(START, &goal, "");
        change(&self.engine, now, |_| (Some(goal), ())).await?;
        Ok(prompt)
    }

    pub async fn resume_goal(
        &self,
        note: &str,
        now: TimestampMs,
    ) -> Result<Option<String>, TurnLoopError> {
        let limits = goal_limits(&self.engine.configuration.get());
        let (goal, is_resumed) = change(&self.engine, now, |goal| match goal {
            Some(goal) if goal.can_be_resumed() => (Some(goal.resumed(limits, now)), true),
            other => (other, false),
        })
        .await?;
        Ok(goal
            .filter(|_| is_resumed)
            .map(|goal| goal_prompt(RESUME, &goal, note)))
    }

    pub async fn pause_goal(&self, now: TimestampMs) -> Result<bool, TurnLoopError> {
        pause(&self.engine, now).await
    }

    pub async fn clear_goal(&self, now: TimestampMs) -> Result<bool, TurnLoopError> {
        change(&self.engine, now, |goal| (None, goal.is_some()))
            .await
            .map(|(_, had_goal)| had_goal)
    }
}

pub(in crate::session::turn_loop) async fn current(engine: &SessionEngine) -> Option<Goal> {
    if engine.child_prompt.is_some() {
        return None;
    }
    goals(engine).current().await.ok().flatten()
}

pub(in crate::session::turn_loop) async fn after_turn(
    engine: &SessionEngine,
    turn: &CompletedTurn,
    earlier_goal: Option<&Goal>,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<(), TurnLoopError> {
    if engine.child_prompt.is_some() || engine.interrupt_signal.is_requested() {
        return Ok(());
    }
    let Some(goal) = goals(engine).current().await.map_err(TurnLoopError::Goal)? else {
        return Ok(());
    };
    match goal.status {
        GoalStatus::Active => go_on(engine, turn, &goal, now).await,
        GoalStatus::Completed | GoalStatus::Blocked
            if earlier_goal.is_none_or(|earlier| {
                earlier.is_active() || earlier.started_at != goal.started_at
            }) =>
        {
            tell(engine, end_message(&goal));
            Ok(())
        }
        _ => Ok(()),
    }
}

pub(in crate::session::turn_loop) async fn pause_with_notice(
    engine: &SessionEngine,
    reason: PauseReason,
    now: TimestampMs,
) {
    if engine.child_prompt.is_some() {
        return;
    }
    match pause(engine, now).await {
        Ok(true) => tell(
            engine,
            match reason {
                PauseReason::Interrupted => t!(GOAL_PAUSED_INTERRUPTED),
                PauseReason::TurnFailed => t!(GOAL_PAUSED_TURN_FAILED),
            }
            .to_string(),
        ),
        Ok(false) => {}
        Err(error) => engine.debug_log.record(
            now,
            DebugEventKind::Error {
                operation: "pause_goal".to_owned(),
                context: None,
                message: error.to_string(),
            },
        ),
    }
}

async fn go_on(
    engine: &SessionEngine,
    turn: &CompletedTurn,
    goal: &Goal,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<(), TurnLoopError> {
    let made_progress = made_progress(engine, turn).await?;
    if !made_progress {
        wait_for_subagents(engine).await;
    }
    if engine.interrupt_signal.is_requested() || has_waiting_input(engine).await? {
        return Ok(());
    }
    let used_tokens = used_tokens(engine, goal).await?;
    let (goal, stop) = change(engine, now(), |goal| match goal {
        Some(goal) if goal.is_active() => {
            let (goal, stop) = goal.after_turn(made_progress, used_tokens);
            (Some(goal), stop)
        }
        other => (other, None),
    })
    .await?;
    let Some(goal) = goal else {
        return Ok(());
    };
    if let Some(stop) = stop {
        tell(engine, stop_message(stop, &goal));
    } else if goal.is_active() && !engine.interrupt_signal.is_requested() {
        let prompt = goal_prompt(CONTINUE, &goal, "");
        admit_input(&engine.input_admission, prompt, now()).await?;
    }
    Ok(())
}

async fn made_progress(
    engine: &SessionEngine,
    turn: &CompletedTurn,
) -> Result<bool, TurnLoopError> {
    let first = turn.user_entries.first().map(|entry| entry.ordinal);
    let entries = engine
        .entry_tree
        .branch_entries(turn.boundary_entry.ordinal, first)
        .await
        .map_err(TurnLoopError::EntryTree)?;
    Ok(entries
        .iter()
        .filter(|entry| entry.kind == EntryKind::ToolResult)
        .filter_map(|entry| payload_tool_result(&entry.payload).ok())
        .any(|result| result.tool_name != GET_GOAL && result.outcome().succeeded()))
}

async fn used_tokens(engine: &SessionEngine, goal: &Goal) -> Result<i64, TurnLoopError> {
    if goal.stated_limits.tokens.is_none() {
        return Ok(0);
    }
    let requests = engine.usage.all().await.map_err(TurnLoopError::Session)?;
    let tokens: u64 = requests
        .iter()
        .filter(|request| {
            request.kind != RequestKind::Side && request.created_at >= goal.tokens_counted_since
        })
        .filter_map(|request| request.usage)
        .map(|usage| usage.total_input() + usage.output)
        .sum();
    Ok(i64::try_from(tokens).unwrap_or(i64::MAX))
}

async fn wait_for_subagents(engine: &SessionEngine) {
    let Some(children) = &engine.children else {
        return;
    };
    let cancel = engine.interrupt_signal.token();
    while !cancel.is_cancelled()
        && current(engine).await.is_some_and(|goal| goal.is_active())
        && !has_waiting_input(engine).await.unwrap_or(true)
        && children
            .visible_children()
            .await
            .iter()
            .any(|child| child.state.is_active())
    {
        tokio::select! {
            () = cancel.cancelled() => {}
            () = tokio::time::sleep(TIME_BETWEEN_LOOKS_AT_SUBAGENTS) => {}
        }
    }
}

async fn has_waiting_input(engine: &SessionEngine) -> Result<bool, TurnLoopError> {
    engine
        .input_admission
        .pending_inputs_after(None, std::num::NonZeroU16::MIN)
        .await
        .map(|inputs| !inputs.is_empty())
        .map_err(TurnLoopError::InputAdmission)
}

fn goals(engine: &SessionEngine) -> SessionGoals {
    SessionGoals::new(&engine.database)
}

async fn pause(engine: &SessionEngine, now: TimestampMs) -> Result<bool, TurnLoopError> {
    change(engine, now, |goal| match goal {
        Some(goal) if goal.is_active() => (Some(goal.paused()), true),
        other => (other, false),
    })
    .await
    .map(|(_, is_paused)| is_paused)
}

async fn change<T: Send>(
    engine: &SessionEngine,
    now: TimestampMs,
    change: impl FnOnce(Option<Goal>) -> (Option<Goal>, T) + Send,
) -> Result<(Option<Goal>, T), TurnLoopError> {
    let changed: Result<_, DatabaseError> = goals(engine)
        .change(now, |before| {
            let (after, answer) = change(before.clone());
            let is_changed = after != before;
            (after, (answer, is_changed))
        })
        .await;
    let (goal, (answer, is_changed)) = changed.map_err(TurnLoopError::Goal)?;
    if is_changed {
        engine
            .events
            .emit(SessionEvent::GoalUpdated { goal: goal.clone() });
    }
    Ok((goal, answer))
}

fn goal_prompt(template: &str, goal: &Goal, note: &str) -> String {
    render_template(
        prompt_text(template),
        &[
            ("objective", goal.objective.as_str()),
            ("turn", &goal.turns.to_string()),
            ("max_turns", &goal.limits.turns.to_string()),
            ("limits", &limits_text(goal)),
            ("note", note),
        ],
    )
    .trim_end()
    .to_owned()
}

fn stop_message(stop: GoalStop, goal: &Goal) -> String {
    match stop {
        GoalStop::TurnLimit => t!(GOAL_PAUSED_TURN_LIMIT, turns = goal.turns),
        GoalStop::TokenLimit => t!(
            GOAL_PAUSED_TOKEN_LIMIT,
            used = goal.used_tokens,
            limit = goal.stated_limits.tokens.unwrap_or_default()
        ),
        GoalStop::NoProgress => {
            t!(GOAL_PAUSED_NO_PROGRESS, turns = goal.turns_without_progress)
        }
    }
    .to_string()
}

fn end_message(goal: &Goal) -> String {
    match goal.status {
        GoalStatus::Blocked => t!(GOAL_BLOCKED, note = goal.progress_note.as_str()),
        _ => t!(GOAL_COMPLETED),
    }
    .to_string()
}

fn tell(engine: &SessionEngine, message: String) {
    engine.events.emit(SessionEvent::SystemNotice { message });
}
