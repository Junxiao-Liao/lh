use std::sync::Arc;

use rust_i18n::t;

use crate::{
    provider::ToolCall,
    session_plan::PlanWriter,
    tools::{Tool, ToolCallContext, results::ToolResult},
};

use super::{plan_arguments, plan_result};
use super::super::strings::PLAN_WRITE_FAILED;

/// The parent-only session plan tool. It writes session state, not the
/// workspace, so it passes no approval gate; every update is recorded as the
/// ordinary tool call and result entries.
pub struct PlanTool {
    writer: Arc<dyn PlanWriter>,
}

impl PlanTool {
    pub fn new(writer: Arc<dyn PlanWriter>) -> Self {
        Self { writer }
    }
}

#[async_trait::async_trait]
impl Tool for PlanTool {
    fn name(&self) -> &str {
        "plan"
    }

    fn description(&self) -> &str {
        "Maintain the session plan: an ordered checklist of the work. Each call replaces the \
         whole list. Use it for multi-step work, mark an entry in_progress when starting it, \
         keep at most one entry in_progress, and mark entries completed when done. Preserve user \
         edits beyond the requested change. A completed entry is direction, not evidence; tool \
         records remain the proof. The plan never restricts tools or approvals."
    }

    fn input_schema(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "entries": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "content": { "type": "string" },
                            "priority": { "type": "string", "enum": ["high", "medium", "low"] },
                            "status": { "type": "string", "enum": ["pending", "in_progress", "completed"] }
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