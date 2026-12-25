use std::{path::PathBuf, sync::Arc};

use rust_i18n::t;
use serde_json::{Value as Json, json};

use crate::{
    configuration::SharedConfiguration,
    extension_trust::TrustDecider,
    mcp::{
        error::McpError,
        manager::{McpCallContext, McpClientManager},
        strings::{CALL_ARGUMENTS_NOT_OBJECT, INVALID_ARGUMENTS, SERVER_NOT_TEXT, TOOL_NOT_TEXT},
        types::McpToolCallResult,
    },
    provider::ToolCall,
    tools::{EffectOutcome, ExecutionOutcome, ExternalOutput, Tool, ToolCallContext, ToolResult},
};

use super::{configured_idle_timeout, parse_object_with_allowed_keys};

pub struct McpCallTool {
    manager: Arc<McpClientManager>,
    configuration: SharedConfiguration,
    trust: Arc<dyn TrustDecider>,
    workspace_root: PathBuf,
    session_id: String,
}

impl McpCallTool {
    pub fn new(
        manager: Arc<McpClientManager>,
        configuration: SharedConfiguration,
        trust: Arc<dyn TrustDecider>,
        workspace_root: PathBuf,
        session_id: String,
    ) -> Self {
        Self {
            manager,
            configuration,
            trust,
            workspace_root,
            session_id,
        }
    }
}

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
        let mcp_ctx = McpCallContext {
            approver: context.approval,
            trust: self.trust.as_ref(),
            call_entry: context.call_entry,
            now: context.now,
            cancel: &context.cancel,
            default_idle_timeout: configured_idle_timeout(&self.configuration),
        };
        match Box::pin(self.manager.call_tool(&server, &tool, arguments, &mcp_ctx)).await {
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
        ExternalOutput {
            text: outcome.text,
            file_prefix: "mcp-call",
            workspace_root: &self.workspace_root,
            session_id: &self.session_id,
        }
        .attach_to(
            ToolResult::new(call, execution_outcome, EffectOutcome::Possible),
            context,
        )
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
