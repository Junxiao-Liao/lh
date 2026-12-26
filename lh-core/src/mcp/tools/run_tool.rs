use rust_i18n::t;
use serde_json::{Value as Json, json};

use crate::{
    mcp::{
        sandbox_lua::run_mcp_lua,
        strings::{INVALID_ARGUMENTS, SCRIPT_NOT_TEXT},
    },
    provider::ToolCall,
    tools::{Tool, ToolCallContext, ToolResult},
};

use super::{McpToolSetup, configured_max_sub_calls, parse_object_with_allowed_keys};

pub(super) struct McpRunTool(pub(super) McpToolSetup);

#[async_trait::async_trait]
impl Tool for McpRunTool {
    fn name(&self) -> &str {
        "mcp_run"
    }

    fn description(&self) -> &str {
        crate::prompts::mcp_run_tool_definition().description()
    }

    fn input_schema(&self) -> Json {
        let def = crate::prompts::mcp_run_tool_definition();
        json!({
            "type": "object",
            "properties": {
                "script": { "type": "string", "description": def.param("script") }
            },
            "required": ["script"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        const ALLOWED: &[&str] = &["script", "timeout_ms"];
        let args = match parse_object_with_allowed_keys("mcp_run", &call.arguments, ALLOWED) {
            Ok(args) => args,
            Err(message) => return ToolResult::rejected(call, message),
        };
        let Some(script) = args
            .get("script")
            .and_then(Json::as_str)
            .filter(|s| !s.trim().is_empty())
        else {
            return ToolResult::rejected(
                call,
                t!(
                    INVALID_ARGUMENTS,
                    tool = "mcp_run",
                    error = t!(SCRIPT_NOT_TEXT)
                )
                .to_string(),
            );
        };
        let ran = Box::pin(run_mcp_lua(
            &self.0.manager,
            script,
            configured_max_sub_calls(Some(&self.0.configuration), "mcp"),
            &self.0.call_context(context),
        ))
        .await;
        let (text, result) = match ran {
            Ok(output) => (output, ToolResult::completed(call, String::new())),
            Err(output) => (output, ToolResult::failed(call, String::new(), true)),
        };
        self.0
            .output(text, "mcp-run")
            .attach_to(result, context)
            .await
    }
}
