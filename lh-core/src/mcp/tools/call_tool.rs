use rust_i18n::t;
use serde_json::{Value as Json, json};

use crate::{
    mcp::{
        error::McpError,
        strings::{CALL_ARGUMENTS_NOT_OBJECT, INVALID_ARGUMENTS, SERVER_NOT_TEXT, TOOL_NOT_TEXT},
        types::McpToolCallResult,
    },
    provider::ToolCall,
    tools::{EffectOutcome, ExecutionOutcome, Tool, ToolCallContext, ToolResult},
};

use super::{McpToolSetup, parse_object_with_allowed_keys, received_images::ReceivedImages};

pub(super) struct McpCallTool(pub(super) McpToolSetup);

#[async_trait::async_trait]
impl Tool for McpCallTool {
    fn name(&self) -> &str {
        "mcp_call"
    }

    fn description(&self) -> &str {
        crate::prompts::mcp_call_tool_definition().description()
    }

    fn input_schema(&self) -> Json {
        let def = crate::prompts::mcp_call_tool_definition();
        json!({
            "type": "object",
            "properties": {
                "server": { "type": "string", "description": def.param("server") },
                "tool": { "type": "string", "description": def.param("tool") },
                "arguments": { "type": "object", "description": def.param("arguments") }
            },
            "required": ["server", "tool", "arguments"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let (server, tool, arguments) = match parse_call_arguments(call) {
            Ok(parsed) => parsed,
            Err(result) => return *result,
        };
        let mcp_context = self.0.call_context(context);
        let called = self
            .0
            .manager
            .call_tool(&server, &tool, arguments, &mcp_context);
        match Box::pin(called).await {
            Ok(outcome) => self.build_success_result(call, context, outcome).await,
            Err(error) => {
                let is_rejected = matches!(
                    error,
                    McpError::SchemaMismatch { .. }
                        | McpError::ServerNotFound { .. }
                        | McpError::ToolNotFound { .. }
                        | McpError::ApprovalDenied { .. }
                );
                if is_rejected {
                    ToolResult::rejected(call, error.to_string())
                } else {
                    ToolResult::failed(call, error.to_string(), error.may_have_changed_something())
                }
            }
        }
    }
}

impl McpCallTool {
    async fn build_success_result(
        &self,
        call: &ToolCall,
        context: &ToolCallContext<'_>,
        outcome: McpToolCallResult,
    ) -> ToolResult {
        let execution_outcome = if outcome.is_error {
            ExecutionOutcome::Failed
        } else {
            ExecutionOutcome::Completed
        };
        let received = ReceivedImages::store(&outcome.content, &self.0, context).await;
        let text = std::iter::once(outcome.text)
            .chain(received.problems)
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        let result = ToolResult {
            images: received.stored,
            ..ToolResult::new(call, execution_outcome, EffectOutcome::Possible)
        };
        self.0
            .output(text, "mcp-call")
            .attach_to(result, context)
            .await
    }
}

fn parse_call_arguments(call: &ToolCall) -> Result<(String, String, Json), Box<ToolResult>> {
    const ALLOWED: &[&str] = &["server", "tool", "arguments"];
    let args = parse_object_with_allowed_keys("mcp_call", &call.arguments, ALLOWED)
        .map_err(|message| Box::new(ToolResult::rejected(call, message)))?;
    let Some(server) = args
        .get("server")
        .and_then(Json::as_str)
        .filter(|s| !s.trim().is_empty())
    else {
        return Err(Box::new(ToolResult::rejected(
            call,
            t!(
                INVALID_ARGUMENTS,
                tool = "mcp_call",
                error = t!(SERVER_NOT_TEXT)
            )
            .to_string(),
        )));
    };
    let Some(tool) = args
        .get("tool")
        .and_then(Json::as_str)
        .filter(|s| !s.trim().is_empty())
    else {
        return Err(Box::new(ToolResult::rejected(
            call,
            t!(
                INVALID_ARGUMENTS,
                tool = "mcp_call",
                error = t!(TOOL_NOT_TEXT)
            )
            .to_string(),
        )));
    };
    let Some(arguments) = args.get("arguments").filter(|val| val.is_object()).cloned() else {
        return Err(Box::new(ToolResult::rejected(
            call,
            t!(
                INVALID_ARGUMENTS,
                tool = "mcp_call",
                error = t!(CALL_ARGUMENTS_NOT_OBJECT)
            )
            .to_string(),
        )));
    };
    Ok((server.to_owned(), tool.to_owned(), arguments))
}
