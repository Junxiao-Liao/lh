use std::path::PathBuf;

use serde_json::Value;

use crate::{
    extensions::{
        install::{InstallScope, InstallStore},
        manifest::TrustStore,
    },
    provider::ToolCall,
    tools::{
        DEFAULT_OUTPUT_LIMITS, EffectOutcome, ExecutionLocation, ExecutionOutcome, Tool,
        ToolCallContext, ToolResult, bound_head,
    },
};

use super::{args::parse_action_args, schema::input_schema};

pub struct ExtensionManagerTool {
    pub(super) workspace_root: PathBuf,
    pub(super) home: PathBuf,
    pub(super) user_store: InstallStore,
    pub(super) project_store: InstallStore,
    pub(super) trust_store: TrustStore,
}

impl ExtensionManagerTool {
    pub fn new(
        workspace_root: PathBuf,
        home: PathBuf,
        user_store: InstallStore,
        project_store: InstallStore,
        trust_store: TrustStore,
    ) -> Self {
        Self {
            workspace_root,
            home,
            user_store,
            project_store,
            trust_store,
        }
    }

    pub(super) fn store_for(&self, scope: InstallScope) -> &InstallStore {
        match scope {
            InstallScope::User => &self.user_store,
            InstallScope::Project => &self.project_store,
        }
    }
}

#[async_trait::async_trait]
impl Tool for ExtensionManagerTool {
    fn name(&self) -> &str {
        "extension"
    }

    fn description(&self) -> &str {
        "Manage lh Lua extensions: list, inspect, create, copy (to editable override or new-name fork), diff, revert, sync from upstream provenance, and dry-load verify with file:line diagnostics. Load the extension-authoring skill before creating or editing extensions."
    }

    fn input_schema(&self) -> Value {
        input_schema()
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let (action, args) = match parse_action_args(&call.arguments) {
            Ok(parsed) => parsed,
            Err(message) => return rejected(call, message),
        };

        match action.as_str() {
            "list" => self.handle_list(call).await,
            "inspect" => self.handle_inspect(call, &args).await,
            "create" => self.handle_create(call, &args, context).await,
            "copy" => self.handle_copy(call, &args, context).await,
            "diff" => self.handle_diff(call, &args),
            "revert" => self.handle_revert(call, &args, context).await,
            "sync" => self.handle_sync(call, &args, context).await,
            "verify" => self.handle_verify(call, &args).await,
            other => self.handle_vm_or_unknown(other, call, &args, context).await,
        }
    }
}

pub(super) fn completed(call: &ToolCall, text: String, effect: EffectOutcome) -> ToolResult {
    let bounded = bound_head(&text, &DEFAULT_OUTPUT_LIMITS);
    ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: call.call_id.clone(),
        tool_name: call.tool_name.clone(),
        operation: call.arguments.clone(),
        execution_outcome: ExecutionOutcome::Completed,
        effect_outcome: effect,
        termination: None,
        exit_code: None,
        bounded_output: bounded.text,
        omission: bounded.omission,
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

pub(super) fn rejected(call: &ToolCall, message: String) -> ToolResult {
    ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: call.call_id.clone(),
        tool_name: call.tool_name.clone(),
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

pub(super) fn failed(call: &ToolCall, message: String, effect: EffectOutcome) -> ToolResult {
    ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: call.call_id.clone(),
        tool_name: call.tool_name.clone(),
        operation: call.arguments.clone(),
        execution_outcome: ExecutionOutcome::Failed,
        effect_outcome: effect,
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
