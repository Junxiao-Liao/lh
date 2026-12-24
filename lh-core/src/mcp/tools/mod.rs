mod call_tool;
mod run_tool;
mod search_tool;

use std::{sync::Arc, time::Duration};

use rust_i18n::t;
use serde_json::Value as Json;

use crate::{
    configuration::{SharedConfiguration, extension_config_key_name},
    extension_trust::{FailClosedTrust, TrustDecider},
    mcp::{
        strings::INVALID_ARGUMENTS,
        types::{
            DEFAULT_IDLE_TIMEOUT_SECS, DEFAULT_MAX_SUB_CALLS, MAX_IDLE_TIMEOUT_SECS,
            MAX_SUB_CALLS_LIMIT, MIN_IDLE_TIMEOUT_SECS,
        },
    },
    provider::ToolCall,
    tools::{EffectOutcome, ExecutionLocation, ExecutionOutcome, ToolResult},
};

pub use self::{call_tool::McpCallTool, run_tool::McpRunTool, search_tool::McpSearchTool};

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

pub(super) fn configured_max_sub_calls(configuration: &SharedConfiguration) -> usize {
    let key = extension_config_key_name("mcp", "max_sub_calls");
    configuration
        .get()
        .resolved_text(&key)
        .and_then(|text| text.trim().parse::<usize>().ok())
        .map_or(DEFAULT_MAX_SUB_CALLS, |limit| {
            limit.clamp(1, MAX_SUB_CALLS_LIMIT)
        })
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

pub(crate) fn default_trust_decider() -> Arc<dyn TrustDecider> {
    Arc::new(FailClosedTrust)
}

pub(super) fn completed(call: &ToolCall, name: &str, output: String) -> ToolResult {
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

pub(super) fn rejected(call: &ToolCall, name: &str, message: String) -> ToolResult {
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

pub(super) fn failed(
    call: &ToolCall,
    name: &str,
    message: String,
    side_effect_possible: bool,
) -> ToolResult {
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
