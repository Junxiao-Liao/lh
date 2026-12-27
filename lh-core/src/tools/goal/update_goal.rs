use std::sync::Arc;

use rust_i18n::t;
use serde_json::json;

use super::{
    goal_changes::GoalChanges,
    strings::{NO_ACTIVE_GOAL, STORE_FAILED, UPDATED},
};
use crate::{
    provider::ToolCall,
    session_events::{EventSink, SessionEvent},
    session_goal::{Goal, SessionGoals},
    tools::{EffectOutcome, ExecutionOutcome, Tool, ToolCallContext, results::ToolResult},
};

pub(crate) struct UpdateGoalTool {
    goals: SessionGoals,
    events: Arc<dyn EventSink>,
}

impl UpdateGoalTool {
    pub(crate) fn new(goals: SessionGoals, events: Arc<dyn EventSink>) -> Self {
        Self { goals, events }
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
                "criteria": { "type": "string", "description": definition.param("criteria") },
                "progress_note": { "type": "string", "description": definition.param("progress_note") }
            },
            "required": ["status"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let changes = match GoalChanges::parse(&call.arguments) {
            Ok(changes) => changes,
            Err(reason) => return ToolResult::rejected(call, reason),
        };
        let status = changes.status;
        let changed = self
            .goals
            .change(context.now, |goal| match goal {
                Some(goal) if goal.is_active() => (Some(changes.applied_to(goal)), true),
                other => (other, false),
            })
            .await;
        match changed {
            Ok((goal, true)) => self.updated(call, goal, status.as_str()),
            Ok((_, false)) => ToolResult::rejected(call, t!(NO_ACTIVE_GOAL).to_string()),
            Err(error) => ToolResult::failed(
                call,
                t!(STORE_FAILED, detail = error.to_string()).to_string(),
                false,
            ),
        }
    }
}

impl UpdateGoalTool {
    fn updated(&self, call: &ToolCall, goal: Option<Goal>, status: &str) -> ToolResult {
        self.events.emit(SessionEvent::GoalUpdated { goal });
        ToolResult::new(call, ExecutionOutcome::Completed, EffectOutcome::Committed)
            .with_output(t!(UPDATED, status = status).to_string())
    }
}
