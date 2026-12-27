use rust_i18n::t;
use serde_json::json;

use super::{GET_GOAL, strings::STORE_FAILED};
use crate::{
    provider::ToolCall,
    session_goal::{Goal, SessionGoals},
    tools::{Tool, ToolCallContext, results::ToolResult},
};

pub(crate) struct GetGoalTool {
    goals: SessionGoals,
}

impl GetGoalTool {
    pub(crate) fn new(goals: SessionGoals) -> Self {
        Self { goals }
    }
}

#[async_trait::async_trait]
impl Tool for GetGoalTool {
    fn name(&self) -> &str {
        GET_GOAL
    }

    fn description(&self) -> &str {
        crate::prompts::get_goal_tool_definition().description()
    }

    fn input_schema(&self) -> serde_json::Value {
        json!({ "type": "object", "properties": {}, "additionalProperties": false })
    }

    async fn execute(&self, call: &ToolCall, _context: &ToolCallContext<'_>) -> ToolResult {
        match self.goals.current().await {
            Ok(goal) => ToolResult::completed(
                call,
                json!({ "goal": goal.as_ref().map(shown) }).to_string(),
            ),
            Err(error) => ToolResult::failed(
                call,
                t!(STORE_FAILED, detail = error.to_string()).to_string(),
                false,
            ),
        }
    }
}

fn shown(goal: &Goal) -> serde_json::Value {
    json!({
        "objective": goal.objective,
        "status": goal.status.as_str(),
        "criteria": goal.criteria,
        "progress_note": goal.progress_note,
        "turns_left": (goal.limits.turns - goal.turns).max(0),
    })
}
