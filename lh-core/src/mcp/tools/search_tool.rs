use std::sync::Arc;

use rust_i18n::t;
use serde_json::{Value as Json, json};

use crate::{
    configuration::SharedConfiguration,
    extension_trust::TrustDecider,
    mcp::{
        catalog::{DEFAULT_SEARCH_LIMIT, MAX_SEARCH_LIMIT},
        manager::{McpCallContext, McpClientManager, McpToolSearch},
        strings::{INVALID_ARGUMENTS, TOOL_LIST_EMPTY, UNAVAILABLE_SERVERS},
        types::{McpSearchResults, list_unavailable_servers},
    },
    provider::ToolCall,
    tools::{Tool, ToolCallContext, ToolResult},
};

use super::{completed, configured_idle_timeout, failed, parse_object_with_allowed_keys, rejected};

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
            .map_or(DEFAULT_SEARCH_LIMIT, |n| {
                (n as usize).clamp(1, MAX_SEARCH_LIMIT)
            });
        let refresh = args.get("refresh").and_then(Json::as_bool).unwrap_or(false);
        let mcp_ctx = McpCallContext {
            approver: context.approval,
            trust: self.trust.as_ref(),
            call_entry: context.call_entry,
            now: context.now,
            cancel: &context.cancel,
            default_idle_timeout: configured_idle_timeout(&self.configuration),
        };
        match Box::pin(self.manager.search_tools(
            &McpToolSearch {
                query,
                server_filter: server,
                exact_tool: tool,
                exact_names: &names,
                limit,
                refresh,
            },
            &mcp_ctx,
        ))
        .await
        {
            Ok(results) => completed(call, "mcp_search", describe(&results)),
            Err(error) => failed(call, "mcp_search", error.to_string(), false),
        }
    }
}

fn describe(results: &McpSearchResults) -> String {
    let matches = if results.tools.is_empty() {
        t!(TOOL_LIST_EMPTY).to_string()
    } else {
        serde_json::to_string_pretty(&results.tools).unwrap_or_else(|_| "[]".to_owned())
    };
    if results.unavailable.is_empty() {
        return matches;
    }
    let unavailable = t!(
        UNAVAILABLE_SERVERS,
        servers = list_unavailable_servers(&results.unavailable)
    );
    format!("{matches}\n\n{unavailable}")
}
