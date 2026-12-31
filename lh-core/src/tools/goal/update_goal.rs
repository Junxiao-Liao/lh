use std::sync::Arc;

use rust_i18n::t;
use serde_json::json;

use super::{
    goal_changes::{GoalChanges, GoalRequest, NewGoal},
    strings::{
        ALREADY_ACTIVE, LIMIT_TOKENS, LIMIT_TURNS, LIMITS_CHANGED, NO_ACTIVE_GOAL, STARTED,
        STORE_FAILED, UPDATED,
    },
};
use crate::{
    configuration::SharedConfiguration,
    prompts::{prompt_text, render_template},
    provider::ToolCall,
    session_events::{EventSink, SessionEvent},
    session_goal::{Goal, GoalLimits, SessionGoals, StatedGoalLimits, goal_limits, limits_text},
    store::{DatabaseError, TimestampMs},
    tools::{EffectOutcome, ExecutionOutcome, Tool, ToolCallContext, results::ToolResult},
};

const SET: &str = include_str!("../../../prompts/goal/set.md");
const CONFIGURED_TURNS: &str = include_str!("../../../prompts/goal/configured_turns.md");

pub(crate) struct UpdateGoalTool {
    goals: SessionGoals,
    configuration: SharedConfiguration,
    events: Arc<dyn EventSink>,
}

impl UpdateGoalTool {
    pub(crate) fn new(
        goals: SessionGoals,
        configuration: SharedConfiguration,
        events: Arc<dyn EventSink>,
    ) -> Self {
        Self {
            goals,
            configuration,
            events,
        }
    }
}

#[async_trait::async_trait]
impl Tool for UpdateGoalTool {
    fn name(&self) -> &str {
        "update_goal"
    }

    fn description(&self) -> &str {
        crate::prompts::update_goal_tool_definition().description()
    }

    fn input_schema(&self) -> serde_json::Value {
        let definition = crate::prompts::update_goal_tool_definition();
        json!({
            "type": "object",
            "properties": {
                "status": { "type": "string", "enum": ["active", "completed", "blocked"], "description": definition.param("status") },
                "objective": { "type": "string", "description": definition.param("objective") },
                "criteria": { "type": "string", "description": definition.param("criteria") },
                "progress_note": { "type": "string", "description": definition.param("progress_note") },
                "max_turns": { "type": "integer", "description": definition.param("max_turns") },
                "max_tokens": { "type": "integer", "description": definition.param("max_tokens") }
            },
            "required": ["status"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let answered = match GoalRequest::parse(&call.arguments) {
            Ok(GoalRequest::Start(goal)) => self.start(call, goal, context.now).await,
            Ok(GoalRequest::Update(changes)) => self.update(call, changes, context.now).await,
            Err(reason) => return ToolResult::rejected(call, reason),
        };
        answered.unwrap_or_else(|error| {
            ToolResult::failed(
                call,
                t!(STORE_FAILED, detail = error.to_string()).to_string(),
                false,
            )
        })
    }
}

impl UpdateGoalTool {
    async fn start(
        &self,
        call: &ToolCall,
        new_goal: NewGoal,
        now: TimestampMs,
    ) -> Result<ToolResult, DatabaseError> {
        let limits = goal_limits(&self.configuration.get());
        let (goal, is_started) = self
            .goals
            .change(now, |goal| match goal {
                Some(goal) if goal.is_active() => (Some(goal), false),
                _ => (Some(new_goal.started(limits, now)), true),
            })
            .await?;
        if !is_started {
            return Ok(ToolResult::rejected(call, t!(ALREADY_ACTIVE).to_string()));
        }
        self.tell(&t!(STARTED), new_goal.limits, limits);
        let answer = render_template(
            prompt_text(SET),
            &[(
                "limits",
                &goal.as_ref().map(limits_text).unwrap_or_default(),
            )],
        );
        let answer = with_configured_turns(answer, new_goal.limits, limits);
        Ok(self.changed(call, goal, answer))
    }

    async fn update(
        &self,
        call: &ToolCall,
        changes: GoalChanges,
        now: TimestampMs,
    ) -> Result<ToolResult, DatabaseError> {
        let status = changes.status.as_str();
        let stated = changes.limits;
        let configured = goal_limits(&self.configuration.get());
        let (goal, is_updated) = self
            .goals
            .change(now, |goal| match goal {
                Some(goal) if goal.is_active() => {
                    (Some(changes.applied_to(goal, configured, now)), true)
                }
                other => (other, false),
            })
            .await?;
        Ok(if is_updated {
            if stated != StatedGoalLimits::default() {
                self.tell(&t!(LIMITS_CHANGED), stated, configured);
            }
            let answer = t!(UPDATED, status = status).to_string();
            self.changed(
                call,
                goal,
                with_configured_turns(answer, stated, configured),
            )
        } else {
            ToolResult::rejected(call, t!(NO_ACTIVE_GOAL).to_string())
        })
    }

    fn tell(&self, what: &str, stated: StatedGoalLimits, configured: GoalLimits) {
        let turns = stated
            .turns
            .map(|turns| t!(LIMIT_TURNS, turns = turns.min(configured.turns)).to_string());
        let tokens = stated
            .tokens
            .map(|tokens| t!(LIMIT_TOKENS, tokens = tokens).to_string());
        let message = std::iter::once(what.to_owned())
            .chain(turns)
            .chain(tokens)
            .collect::<Vec<_>>()
            .join(" · ");
        self.events.emit(SessionEvent::SystemNotice { message });
    }

    fn changed(&self, call: &ToolCall, goal: Option<Goal>, answer: String) -> ToolResult {
        self.events.emit(SessionEvent::GoalUpdated { goal });
        ToolResult::new(call, ExecutionOutcome::Completed, EffectOutcome::Committed)
            .with_output(answer)
    }
}

fn with_configured_turns(
    answer: String,
    stated: StatedGoalLimits,
    configured: GoalLimits,
) -> String {
    if stated.turns.is_none_or(|turns| turns <= configured.turns) {
        return answer;
    }
    let note = render_template(
        prompt_text(CONFIGURED_TURNS),
        &[("max_turns", &configured.turns.to_string())],
    );
    format!("{answer} {note}")
}
