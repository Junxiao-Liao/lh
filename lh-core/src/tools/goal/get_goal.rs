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
    let mut map = serde_json::Map::new();
    map.insert("objective".to_owned(), json!(goal.objective));
    map.insert("status".to_owned(), json!(goal.status.as_str()));
    if !goal.criteria.is_empty() {
        map.insert("criteria".to_owned(), json!(goal.criteria));
    }
    if !goal.progress_note.is_empty() {
        map.insert("progress_note".to_owned(), json!(goal.progress_note));
    }
    map.insert(
        "turns_left".to_owned(),
        json!((goal.limits.turns - goal.turns).max(0)),
    );
    if let Some(limit) = goal.stated_limits.tokens {
        map.insert(
            "tokens_left".to_owned(),
            json!((limit - goal.used_tokens).max(0)),
        );
    }
    serde_json::Value::Object(map)
}
