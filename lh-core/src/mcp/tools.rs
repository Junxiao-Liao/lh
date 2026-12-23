use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use rust_i18n::t;
use serde_json::{Value as Json, json};

use crate::{
    configuration::{SharedConfiguration, extension_config_key_name},
    extension_trust::{FailClosedTrust, TrustDecider},
    provider::ToolCall,
    tools::{
        DEFAULT_OUTPUT_LIMITS, EffectOutcome, ExecutionLocation, ExecutionOutcome, OutputFileId,
        Tool, ToolCallContext, ToolResult, bound_head, save_spool,
    },
};

use super::{
    catalog::{DEFAULT_SEARCH_LIMIT, MAX_SEARCH_LIMIT},
    manager::{McpCallContext, McpClientManager},
    sandbox_lua::{DEFAULT_TIMEOUT_MS, MAX_TIMEOUT_MS, run_mcp_lua},
    strings::{INVALID_ARGUMENTS, TOOL_LIST_EMPTY},
    types::{DEFAULT_IDLE_TIMEOUT_SECS, DEFAULT_MAX_SUB_CALLS, MAX_IDLE_TIMEOUT_SECS, MAX_SUB_CALLS_LIMIT},
};

static MCP_SPOOL_SEQ: AtomicU64 = AtomicU64::new(1);

fn configured_idle_timeout(configuration: &SharedConfiguration) -> Option<Duration> {
    let key = extension_config_key_name("mcp", "idle_timeout_secs");
    configuration
        .get()
        .resolved_text(&key)
        .and_then(|text| text.trim().parse::<u64>().ok())
        .map(|secs| Duration::from_secs(secs.clamp(10, MAX_IDLE_TIMEOUT_SECS)))
        .or(Some(Duration::from_secs(DEFAULT_IDLE_TIMEOUT_SECS)))
}

fn configured_max_sub_calls(configuration: &SharedConfiguration) -> usize {
    let key = extension_config_key_name("mcp", "max_sub_calls");
    configuration
        .get()
        .resolved_text(&key)
        .and_then(|text| text.trim().parse::<usize>().ok())
        .map(|limit| limit.clamp(1, MAX_SUB_CALLS_LIMIT))
        .unwrap_or(DEFAULT_MAX_SUB_CALLS)
}

fn parse_object_with_allowed_keys(
    tool_name: &str,
    raw: &str,
    allowed: &[&str],
) -> Result<serde_json::Map<String, Json>, String> {
    let value: Json = serde_json::from_str(raw).map_err(|error| {
        t!(
            INVALID_ARGUMENTS,
            tool = tool_name,
            error = error.to_string()
        )
        .to_string()
    })?;
    let Json::Object(map) = value else {
        return Err(t!(
            INVALID_ARGUMENTS,
            tool = tool_name,
            error = "expected a JSON object"
        )
        .to_string());
    };
    let mut unknown: Vec<String> = map
        .keys()
        .filter(|key| !allowed.contains(&key.as_str()))
        .cloned()
        .collect();
    if !unknown.is_empty() {
        unknown.sort();
        return Err(t!(
            INVALID_ARGUMENTS,
            tool = tool_name,
            error = format!(
                "unknown keys: {}; allowed: {}",
                unknown.join(", "),
                allowed.join(", ")
            )
        )
        .to_string());
    }
    Ok(map)
}

pub struct McpSearchTool {
    manager: Arc<McpClientManager>,
    configuration: SharedConfiguration,
    trust: Arc<dyn TrustDecider>,
}

impl McpSearchTool {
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
impl Tool for McpSearchTool {
    fn name(&self) -> &str {
        "mcp_search"
    }

    fn description(&self) -> &str {
        crate::prompts::mcp_search_tool_definition().description()
    }

    fn input_schema(&self) -> Json {
        let def = crate::prompts::mcp_search_tool_definition();
        json!({
            "type": "object",
            "properties": {
                "query": { "type": "string", "description": def.param("query") },
                "server": { "type": "string", "description": def.param("server") },
                "tool": { "type": "string", "description": def.param("tool") },
                "names": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": def.param("names")
                },
                "limit": { "type": "integer", "description": def.param("limit") },
                "refresh": { "type": "boolean", "description": def.param("refresh") }
            },
            "additionalProperties": false
        })
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        const ALLOWED: &[&str] = &["query", "server", "tool", "names", "limit", "refresh"];
        let args = match parse_object_with_allowed_keys("mcp_search", &call.arguments, ALLOWED) {
            Ok(args) => args,
            Err(message) => return rejected(call, "mcp_search", message),
        };
        let query = args.get("query").and_then(Json::as_str).unwrap_or("");
        let server = args.get("server").and_then(Json::as_str);
        let tool = args.get("tool").and_then(Json::as_str);
        let names: Vec<String> = match args.get("names") {
            None | Some(Json::Null) => Vec::new(),
            Some(Json::Array(items)) => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    let Some(text) = item.as_str() else {
                        return rejected(
                            call,
                            "mcp_search",
                            t!(
                                INVALID_ARGUMENTS,
                                tool = "mcp_search",
                                error = "names must contain only strings"
                            )
                            .to_string(),
                        );
                    };
                    out.push(text.to_owned());
                }
                out
            }
            Some(_) => {
                return rejected(
                    call,
                    "mcp_search",
                    t!(
                        INVALID_ARGUMENTS,
                        tool = "mcp_search",
                        error = "names must be an array of strings"
                    )
                    .to_string(),
                );
            }
        };
        let limit = args
            .get("limit")
            .and_then(Json::as_u64)
            .map(|n| (n as usize).clamp(1, MAX_SEARCH_LIMIT))
            .unwrap_or(DEFAULT_SEARCH_LIMIT);
        let refresh = args.get("refresh").and_then(Json::as_bool).unwrap_or(false);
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
            .search_tools(query, server, tool, &names, limit, refresh, &mcp_ctx)
            .await
        {
            Ok(matches) => {
                let body = if matches.is_empty() {
                    t!(TOOL_LIST_EMPTY).to_string()
                } else {
                    serde_json::to_string_pretty(&matches).unwrap_or_else(|_| "[]".to_owned())
                };
                completed(call, "mcp_search", body)
            }
            Err(error) => failed(call, "mcp_search", error.to_string(), false),
        }
    }
}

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
        match self.manager.call_tool(server, tool, arguments, &mcp_ctx).await {
            Ok(outcome) => {
                let bounded = bound_head(&outcome.text, &DEFAULT_OUTPUT_LIMITS);
                let (bounded_output, omission, output_file, output_unavailable) =
                    if bounded.omission.is_some() {
                        let seq = MCP_SPOOL_SEQ.fetch_add(1, Ordering::Relaxed);
                        let stem = format!("mcp-call-{}-{seq}", context.call_entry.0);
                        let file_name = format!("{stem}.out");
                        let rel =
                            crate::project_state::session_output_recorded_path(&self.session_id, &file_name);
                        let abs = crate::project_state::session_output_file(
                            &self.workspace_root,
                            &self.session_id,
                            &file_name,
                        );
                        let spool_result = match OutputFileId::new(stem) {
                            Ok(id) => save_spool(
                                &abs,
                                outcome.text.as_bytes(),
                                context.output,
                                &id,
                                &rel,
                                context.now,
                            )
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
                    super::types::McpError::SchemaMismatch { .. }
                        | super::types::McpError::ServerNotFound { .. }
                        | super::types::McpError::ToolNotFound { .. }
                        | super::types::McpError::ApprovalDenied { .. }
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
            .map(|ms| ms.clamp(100, MAX_TIMEOUT_MS))
            .unwrap_or(DEFAULT_TIMEOUT_MS);
        let max_sub_calls = configured_max_sub_calls(&self.configuration);
        let mcp_ctx = McpCallContext {
            approver: context.approval,
            trust: self.trust.as_ref(),
            call_entry: context.call_entry,
            now: context.now,
            cancel: &context.cancel,
            idle_timeout_override: configured_idle_timeout(&self.configuration),
        };
        match run_mcp_lua(&self.manager, script, timeout_ms, max_sub_calls, &mcp_ctx).await {
            Ok(output) => completed(call, "mcp_run", output),
            Err(error) => failed(call, "mcp_run", error.to_string(), true),
        }
    }
}

pub fn default_trust_decider() -> Arc<dyn TrustDecider> {
    Arc::new(FailClosedTrust)
}

fn completed(call: &ToolCall, name: &str, output: String) -> ToolResult {
    ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: call.call_id.clone(),
        tool_name: name.to_owned(),
        operation: call.arguments.clone(),
        execution_outcome: ExecutionOutcome::Completed,
        effect_outcome: EffectOutcome::None,
        termination: None,
        exit_code: None,
        bounded_output: Some(output),
        omission: None,
        output_file: None,
        output_unavailable: false,
        served: None,
        files: None,
        edit_mode: None,
        image: None,
        task: None,
        child: None,
    }
}

fn rejected(call: &ToolCall, name: &str, message: String) -> ToolResult {
    ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: call.call_id.clone(),
        tool_name: name.to_owned(),
        operation: call.arguments.clone(),
        execution_outcome: ExecutionOutcome::Rejected,
        effect_outcome: EffectOutcome::None,
        termination: None,
        exit_code: None,
        bounded_output: Some(message),
        omission: None,
        output_file: None,
        output_unavailable: false,
        served: None,
        files: None,
        edit_mode: None,
        image: None,
        task: None,
        child: None,
    }
}

fn failed(call: &ToolCall, name: &str, message: String, side_effect_possible: bool) -> ToolResult {
    ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: call.call_id.clone(),
        tool_name: name.to_owned(),
        operation: call.arguments.clone(),
        execution_outcome: ExecutionOutcome::Failed,
        effect_outcome: if side_effect_possible {
            EffectOutcome::Possible
        } else {
            EffectOutcome::None
        },
        termination: None,
        exit_code: None,
        bounded_output: Some(message),
        omission: None,
        output_file: None,
        output_unavailable: false,
        served: None,
        files: None,
        edit_mode: None,
        image: None,
        task: None,
        child: None,
    }
}
