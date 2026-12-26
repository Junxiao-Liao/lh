use rust_i18n::t;
use serde_json::{Value as Json, json};

use crate::{
    mcp::{
        catalog::DEFAULT_SEARCH_LIMIT,
        manager::McpToolSearch,
        strings::{
            INVALID_ARGUMENTS, MORE_MATCHES, NAMES_NOT_LIST, NAMES_NOT_TEXT, TOOL_LIST_EMPTY,
            UNAVAILABLE_SERVERS,
        },
        types::{McpSearchResults, list_unavailable_servers},
    },
    provider::ToolCall,
    tools::{Tool, ToolCallContext, ToolResult},
};

use super::{McpToolSetup, parse_object_with_allowed_keys};

const MOST_NAMES_SHOWN: usize = 100;

pub(super) struct McpSearchTool(pub(super) McpToolSetup);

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
            Err(message) => return ToolResult::rejected(call, message),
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
                        return ToolResult::rejected(
                            call,
                            t!(
                                INVALID_ARGUMENTS,
                                tool = "mcp_search",
                                error = t!(NAMES_NOT_TEXT)
                            )
                            .to_string(),
                        );
                    };
                    out.push(text.to_owned());
                }
                out
            }
            Some(_) => {
                return ToolResult::rejected(
                    call,
                    t!(
                        INVALID_ARGUMENTS,
                        tool = "mcp_search",
                        error = t!(NAMES_NOT_LIST)
                    )
                    .to_string(),
                );
            }
        };
        let limit = args
            .get("limit")
            .and_then(Json::as_u64)
            .map_or(DEFAULT_SEARCH_LIMIT, |limit| limit as usize);
        let refresh = args.get("refresh").and_then(Json::as_bool).unwrap_or(false);
        match Box::pin(self.0.manager.search_tools(
            &McpToolSearch {
                query,
                server_filter: server,
                exact_tool: tool,
                exact_names: &names,
                limit,
                refresh,
            },
            &self.0.call_context(context),
        ))
        .await
        {
            Ok(results) => {
                self.0
                    .output(describe(&results), "mcp-search")
                    .attach_to(ToolResult::completed(call, String::new()), context)
                    .await
            }
            Err(error) => ToolResult::failed(call, error.to_string(), false),
        }
    }
}

fn describe(results: &McpSearchResults) -> String {
    let more = (!results.more_matches.is_empty()).then(|| {
        t!(
            MORE_MATCHES,
            count = results.more_matches.len(),
            names = first_names(&results.more_matches)
        )
        .to_string()
    });
    let unavailable = (!results.unavailable.is_empty()).then(|| {
        t!(
            UNAVAILABLE_SERVERS,
            servers = list_unavailable_servers(&results.unavailable)
        )
        .to_string()
    });
    let matches = if results.tools.is_empty() {
        t!(TOOL_LIST_EMPTY).to_string()
    } else {
        serde_json::to_string_pretty(&results.tools).unwrap_or_else(|_| "[]".to_owned())
    };
    more.into_iter()
        .chain(unavailable)
        .chain([matches])
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn first_names(names: &[String]) -> String {
    let shown = names.iter().take(MOST_NAMES_SHOWN).cloned();
    let rest = (names.len() > MOST_NAMES_SHOWN).then(|| "...".to_owned());
    shown.chain(rest).collect::<Vec<_>>().join(", ")
}
