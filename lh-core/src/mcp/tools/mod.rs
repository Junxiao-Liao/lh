mod call_tool;
mod run_tool;
mod search_tool;

use std::{path::PathBuf, sync::Arc, time::Duration};

use rust_i18n::t;
use serde_json::Value as Json;

use crate::{
    configuration::{SharedConfiguration, extension_config_key_name},
    extension_trust::{FailClosedTrust, TrustDecider},
    mcp::{
        manager::{McpCallContext, McpClientManager},
        strings::{ARGUMENTS_NOT_OBJECT, INVALID_ARGUMENTS},
        types::{
            DEFAULT_IDLE_TIMEOUT_SECS, DEFAULT_MAX_SUB_CALLS, MAX_IDLE_TIMEOUT_SECS,
            MIN_IDLE_TIMEOUT_SECS,
        },
    },
    tools::{ExternalOutput, Tool, ToolCallContext},
};

use self::{call_tool::McpCallTool, run_tool::McpRunTool, search_tool::McpSearchTool};

#[derive(Clone)]
pub(crate) struct McpToolSetup {
    pub(crate) manager: Arc<McpClientManager>,
    pub(crate) configuration: SharedConfiguration,
    pub(crate) trust: Arc<dyn TrustDecider>,
    pub(crate) workspace_root: PathBuf,
    pub(crate) session_id: String,
}

impl McpToolSetup {
    fn call_context<'a>(&'a self, context: &'a ToolCallContext<'_>) -> McpCallContext<'a> {
        McpCallContext {
            approver: context.approval,
            trust: self.trust.as_ref(),
            call_entry: context.call_entry,
            now: context.now,
            cancel: &context.cancel,
            default_idle_timeout: configured_idle_timeout(&self.configuration),
        }
    }

    fn output(&self, text: String, file_prefix: &'static str) -> ExternalOutput<'_> {
        ExternalOutput {
            text,
            file_prefix,
            workspace_root: &self.workspace_root,
            session_id: &self.session_id,
        }
    }
}

pub(crate) fn mcp_tools(setup: McpToolSetup) -> [Arc<dyn Tool>; 3] {
    [
        Arc::new(McpSearchTool(setup.clone())),
        Arc::new(McpCallTool(setup.clone())),
        Arc::new(McpRunTool(setup)),
    ]
}

pub(crate) fn configured_idle_timeout(configuration: &SharedConfiguration) -> Duration {
    let key = extension_config_key_name("mcp", "idle_timeout_secs");
    let secs = configuration
        .get()
        .resolved_text(&key)
        .and_then(|text| text.trim().parse::<u64>().ok())
        .map_or(DEFAULT_IDLE_TIMEOUT_SECS, |secs| {
            secs.clamp(MIN_IDLE_TIMEOUT_SECS, MAX_IDLE_TIMEOUT_SECS)
        });
    Duration::from_secs(secs)
}

pub(crate) fn configured_max_sub_calls(
    configuration: Option<&SharedConfiguration>,
    extension_name: &str,
) -> usize {
    let key = extension_config_key_name(extension_name, "max_sub_calls");
    configuration
        .and_then(|configuration| {
            configuration
                .get()
                .resolved_text(&key)
                .and_then(|text| text.trim().parse::<usize>().ok())
        })
        .unwrap_or(DEFAULT_MAX_SUB_CALLS)
}

pub(super) fn parse_object_with_allowed_keys(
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
            error = t!(ARGUMENTS_NOT_OBJECT)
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

pub(crate) fn default_trust_decider() -> Arc<dyn TrustDecider> {
    Arc::new(FailClosedTrust)
}
