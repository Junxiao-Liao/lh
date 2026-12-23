use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use rust_i18n::t;
use serde_json::{Value as Json, json};

use crate::{
    configuration::SharedConfiguration,
    extension_trust::TrustDecider,
    mcp::{
        manager::{McpCallContext, McpClientManager},
        strings::INVALID_ARGUMENTS,
        types::McpError,
    },
    provider::ToolCall,
    store::SpoolCap,
    tools::{
        DEFAULT_OUTPUT_LIMITS, EffectOutcome, ExecutionLocation, ExecutionOutcome, OutputFileId,
        SaveSpoolSpec, Tool, ToolCallContext, ToolResult, bound_head, save_spool_with_cap,
    },
};

use super::{configured_idle_timeout, failed, parse_object_with_allowed_keys, rejected};

static MCP_SPOOL_SEQ: AtomicU64 = AtomicU64::new(1);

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
        const ALLOWED: &[&str] = &["server", "tool", "arguments"];
        let args = match parse_object_with_allowed_keys("mcp_call", &call.arguments, ALLOWED) {
            Ok(args) => args,
            Err(message) => return rejected(call, "mcp_call", message),
        };
        let Some(server) = args
            .get("server")
            .and_then(Json::as_str)
            .filter(|s| !s.trim().is_empty())
        else {
            return rejected(
                call,
                "mcp_call",
                t!(
                    INVALID_ARGUMENTS,
                    tool = "mcp_call",
                    error = "server must be a non-empty string"
                )
                .to_string(),
            );
        };
        let Some(tool) = args
            .get("tool")
            .and_then(Json::as_str)
            .filter(|s| !s.trim().is_empty())
        else {
            return rejected(
                call,
                "mcp_call",
                t!(
                    INVALID_ARGUMENTS,
                    tool = "mcp_call",
                    error = "tool must be a non-empty string"
                )
                .to_string(),
            );
        };
        let Some(arguments) = args.get("arguments").filter(|val| val.is_object()).cloned() else {
            return rejected(
                call,
                "mcp_call",
                t!(
                    INVALID_ARGUMENTS,
                    tool = "mcp_call",
                    error = "arguments must be a JSON object"
                )
                .to_string(),
            );
        };
        let mcp_ctx = McpCallContext {
            approver: context.approval,
            trust: self.trust.as_ref(),
            call_entry: context.call_entry,
            now: context.now,
            cancel: &context.cancel,
            idle_timeout_override: configured_idle_timeout(&self.configuration),
        };
        match self
            .manager
            .call_tool(server, tool, arguments, &mcp_ctx)
            .await
        {
            Ok(outcome) => {
                let bounded = bound_head(&outcome.text, &DEFAULT_OUTPUT_LIMITS);
                let (bounded_output, omission, output_file, output_unavailable) =
                    if bounded.omission.is_some() {
                        let seq = MCP_SPOOL_SEQ.fetch_add(1, Ordering::Relaxed);
                        let stem = format!("mcp-call-{}-{seq}", context.call_entry.0);
                        let file_name = format!("{stem}.out");
                        let rel = crate::project_state::session_output_recorded_path(
                            &self.session_id,
                            &file_name,
                        );
                        let abs = crate::project_state::session_output_file(
                            &self.workspace_root,
                            &self.session_id,
                            &file_name,
                        );
                        let spool_result = match OutputFileId::new(stem) {
                            Ok(id) => save_spool_with_cap(SaveSpoolSpec {
                                spool_path: &abs,
                                bytes: outcome.text.as_bytes(),
                                cap: SpoolCap::external_default(),
                                recorder: context.output,
                                output_file_id: &id,
                                recorded_path: &rel,
                                created_at: context.now,
                            })
                            .await
                            .ok(),
                            Err(_) => None,
                        };
                        let unavailable = spool_result.is_none();
                        (
                            bounded.text.or_else(|| Some(String::new())),
                            bounded.omission,
                            spool_result,
                            unavailable,
                        )
                    } else {
                        (Some(outcome.text), None, None, false)
                    };
                ToolResult {
                    execution_location: ExecutionLocation::Host,
                    call_id: call.call_id.clone(),
                    tool_name: "mcp_call".to_owned(),
                    operation: call.arguments.clone(),
                    execution_outcome: if outcome.is_error {
                        ExecutionOutcome::Failed
                    } else {
                        ExecutionOutcome::Completed
                    },
                    effect_outcome: EffectOutcome::Possible,
                    termination: None,
                    exit_code: None,
                    bounded_output,
                    omission,
                    output_file,
                    output_unavailable,
                    served: None,
                    files: None,
                    edit_mode: None,
                    image: None,
                    task: None,
                    child: None,
                }
            }
            Err(error) => {
                let is_rejected = matches!(
                    error,
                    McpError::SchemaMismatch { .. }
                        | McpError::ServerNotFound { .. }
                        | McpError::ToolNotFound { .. }
                        | McpError::ApprovalDenied { .. }
                );
                if is_rejected {
                    rejected(call, "mcp_call", error.to_string())
                } else {
                    failed(call, "mcp_call", error.to_string(), false)
                }
            }
        }
    }
}
