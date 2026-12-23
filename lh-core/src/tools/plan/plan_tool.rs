use std::sync::Arc;

use rust_i18n::t;

use crate::{
    provider::ToolCall,
    session_plan::PlanWriter,
    tools::{Tool, ToolCallContext, results::ToolResult},
};

use super::super::strings::PLAN_WRITE_FAILED;
use super::{plan_arguments, plan_result};

pub(crate) struct PlanTool {
    writer: Arc<dyn PlanWriter>,
}

impl PlanTool {
    pub(crate) fn new(writer: Arc<dyn PlanWriter>) -> Self {
        Self { writer }
    }
}

#[async_trait::async_trait]
impl Tool for PlanTool {
    fn name(&self) -> &str {
        "plan"
    }

    fn description(&self) -> &str {
        crate::prompts::plan_tool_definition().description()
    }

    fn input_schema(&self) -> serde_json::Value {
        let definition = crate::prompts::plan_tool_definition();
        serde_json::json!({
            "type": "object",
            "properties": {
                "entries": {
                    "type": "array",
                    "description": definition.param("entries"),
                    "items": {
                        "type": "object",
                        "properties": {
                            "content": { "type": "string", "description": definition.param("entries.content") },
                            "priority": { "type": "string", "enum": ["high", "medium", "low"], "description": definition.param("entries.priority") },
                            "status": { "type": "string", "enum": ["pending", "in_progress", "completed"], "description": definition.param("entries.status") }
                        },
                        "required": ["content", "status"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["entries"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let entries = match plan_arguments::parse_arguments(&call.arguments) {
            Ok(entries) => entries,
            Err(error) => return plan_result::rejected(call, error.message()),
        };
        if let Err(error) = self.writer.replace_plan(entries.clone(), context.now).await {
            return plan_result::rejected(
                call,
                t!(PLAN_WRITE_FAILED, detail = error.to_string()).to_string(),
            );
        }
        plan_result::updated(call, &entries)
    }
}
