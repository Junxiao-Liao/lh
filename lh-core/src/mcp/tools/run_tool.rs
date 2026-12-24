use std::sync::Arc;

use rust_i18n::t;
use serde_json::{Value as Json, json};

use crate::{
    configuration::SharedConfiguration,
    extension_trust::TrustDecider,
    mcp::{
        manager::{McpCallContext, McpClientManager},
        sandbox_lua::{DEFAULT_TIMEOUT_MS, MAX_TIMEOUT_MS, run_mcp_lua},
        strings::INVALID_ARGUMENTS,
    },
    provider::ToolCall,
    tools::{Tool, ToolCallContext, ToolResult},
};

use super::{
    completed, configured_idle_timeout, configured_max_sub_calls, failed,
    parse_object_with_allowed_keys, rejected,
};

pub struct McpRunTool {
    manager: Arc<McpClientManager>,
    configuration: SharedConfiguration,
    trust: Arc<dyn TrustDecider>,
}

impl McpRunTool {
    pub fn new(
        manager: Arc<McpClientManager>,
        configuration: SharedConfiguration,
        trust: Arc<dyn TrustDecider>,
    ) -> Self {
        Self {
            manager,
            configuration,
            trust,
        }
    }
}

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
                "script": { "type": "string", "description": def.param("script") },
                "timeout_ms": { "type": "integer", "description": def.param("timeout_ms") }
            },
            "required": ["script"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        const ALLOWED: &[&str] = &["script", "timeout_ms"];
        let args = match parse_object_with_allowed_keys("mcp_run", &call.arguments, ALLOWED) {
            Ok(args) => args,
            Err(message) => return rejected(call, "mcp_run", message),
        };
        let Some(script) = args
            .get("script")
            .and_then(Json::as_str)
            .filter(|s| !s.trim().is_empty())
        else {
            return rejected(
                call,
                "mcp_run",
                t!(
                    INVALID_ARGUMENTS,
                    tool = "mcp_run",
                    error = "script must be a non-empty string"
                )
                .to_string(),
            );
        };
        let timeout_ms = args
            .get("timeout_ms")
            .and_then(Json::as_u64)
            .map_or(DEFAULT_TIMEOUT_MS, |ms| ms.clamp(100, MAX_TIMEOUT_MS));
        let max_sub_calls = configured_max_sub_calls(&self.configuration);
        let mcp_ctx = McpCallContext {
            approver: context.approval,
            trust: self.trust.as_ref(),
            call_entry: context.call_entry,
            now: context.now,
            cancel: &context.cancel,
            idle_timeout_override: configured_idle_timeout(&self.configuration),
        };
        match Box::pin(run_mcp_lua(
            &self.manager,
            script,
            timeout_ms,
            max_sub_calls,
            &mcp_ctx,
        ))
        .await
        {
            Ok(output) => completed(call, "mcp_run", output),
            Err(error) => failed(call, "mcp_run", error.to_string(), true),
        }
    }
}
