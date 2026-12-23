use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use serde_json::{Value as Json, json};

use crate::{
    configuration::SharedConfiguration,
    extensions::{
        capability::{
            effect::{EffectContext, EffectDispatcher},
            registration::ToolRegistration,
        },
        lua::ExtensionRuntime,
        manifest::{ConfigKeyDecl, Primitive, SecretDecl},
    },
    provider::{CredentialStore, ToolCall},
    session_events::EventSink,
    store::SpoolCap,
    tools::{
        DEFAULT_OUTPUT_LIMITS, EffectOutcome, ExecutionLocation, ExecutionOutcome, OutputFileId,
        PathWriteLocks, SaveSpoolSpec, Tool, ToolCallContext, ToolResult, ToolRole, bound_head,
        save_spool_with_cap,
    },
};

static TOOL_SPOOL_SEQ: AtomicU64 = AtomicU64::new(1);

pub(crate) struct ExtensionTool {
    extension_name: String,
    runtime: Arc<ExtensionRuntime>,
    registration: ToolRegistration,
    role_priority: i32,
    declared: Vec<Primitive>,
    config_keys: Vec<ConfigKeyDecl>,
    secrets: Vec<SecretDecl>,
    workspace_root: PathBuf,
    session_id: String,
    write_locks: PathWriteLocks,
    configuration: Option<SharedConfiguration>,
    credentials: Option<CredentialStore>,
    mcp_manager: Option<Arc<crate::mcp::McpClientManager>>,
    events: Option<Arc<dyn EventSink>>,
}

pub(crate) struct ExtensionToolSpec {
    pub extension_name: String,
    pub runtime: Arc<ExtensionRuntime>,
    pub registration: ToolRegistration,
    pub declared: Vec<Primitive>,
    pub config_keys: Vec<ConfigKeyDecl>,
    pub secrets: Vec<SecretDecl>,
    pub workspace_root: PathBuf,
    pub session_id: String,
    pub write_locks: PathWriteLocks,
    pub configuration: Option<SharedConfiguration>,
    pub credentials: Option<CredentialStore>,
}

impl ExtensionTool {
    pub(crate) fn new(spec: ExtensionToolSpec) -> Self {
        Self {
            extension_name: spec.extension_name,
            runtime: spec.runtime,
            registration: spec.registration,
            role_priority: 0,
            declared: spec.declared,
            config_keys: spec.config_keys,
            secrets: spec.secrets,
            workspace_root: spec.workspace_root,
            session_id: spec.session_id,
            write_locks: spec.write_locks,
            configuration: spec.configuration,
            credentials: spec.credentials,
            mcp_manager: None,
            events: None,
        }
    }

    pub(crate) fn with_role_priority(mut self, role_priority: i32) -> Self {
        self.role_priority = role_priority;
        self
    }

    pub(crate) fn with_events(mut self, events: Arc<dyn EventSink>) -> Self {
        self.events = Some(events);
        self
    }

    pub(crate) fn with_mcp_manager(
        mut self,
        mcp_manager: Option<Arc<crate::mcp::McpClientManager>>,
    ) -> Self {
        self.mcp_manager = mcp_manager;
        self
    }
}

#[async_trait::async_trait]
impl Tool for ExtensionTool {
    fn name(&self) -> &str {
        &self.registration.name
    }

    fn description(&self) -> &str {
        &self.registration.description
    }

    fn input_schema(&self) -> serde_json::Value {
        self.registration.input_schema.clone()
    }

    fn role(&self) -> ToolRole {
        self.registration.role
    }

    fn role_priority(&self) -> i32 {
        self.role_priority
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let arguments: Json = match serde_json::from_str(&call.arguments) {
            Ok(arguments) => arguments,
            Err(error) => {
                return rejected_result(
                    call,
                    &self.registration.name,
                    &rust_i18n::t!(
                        crate::extensions::strings::TOOL_INVALID_JSON,
                        tool = self.registration.name.as_str(),
                        error = error.to_string()
                    ),
                );
            }
        };
        let payload = json!({
            "tool-name": self.registration.name,
            "arguments": arguments,
        });
        let effect_context = EffectContext {
            approver: context.approval,
            call_entry: context.call_entry,
            workspace_root: self.workspace_root.clone(),
            session_id: self.session_id.clone(),
            output: context.output,
            interrupt: Arc::clone(&context.interrupt),
            cancel: context.cancel.child_token(),
            now: context.now,
            progress: context.progress.clone(),
            write_locks: self.write_locks.clone(),
            configuration: self.configuration.clone(),
            credentials: self.credentials.clone(),
            mcp_manager: self.mcp_manager.clone(),
            events: self.events.clone(),
        };
        let cancel = context.cancel.clone();
        let mut dispatcher = EffectDispatcher::new(self.declared.clone(), Some(effect_context))
            .with_metadata(
                self.extension_name.clone(),
                self.config_keys.clone(),
                self.secrets.clone(),
            );
        match self
            .runtime
            .dispatch("tool-call", payload, &mut dispatcher, &cancel)
            .await
        {
            Ok(value) => {
                result_from_value(
                    call,
                    &self.registration.name,
                    &value,
                    &self.workspace_root,
                    &self.session_id,
                    context,
                )
                .await
            }
            Err(error) => failed_result(
                call,
                &self.registration.name,
                &error.to_string(),
                dispatcher.side_effect_ran(),
            ),
        }
    }
}

async fn result_from_value(
    call: &ToolCall,
    name: &str,
    value: &Json,
    workspace_root: &std::path::Path,
    session_id: &str,
    context: &ToolCallContext<'_>,
) -> ToolResult {
    let raw_output = match value {
        Json::String(text) => text.clone(),
        Json::Null => String::new(),
        other => other.to_string(),
    };
    let bounded = bound_head(&raw_output, &DEFAULT_OUTPUT_LIMITS);
    let (bounded_output, omission, output_file, output_unavailable) = if bounded.omission.is_some()
    {
        let seq = TOOL_SPOOL_SEQ.fetch_add(1, Ordering::Relaxed);
        let file_stem = format!("ext-tool-{}-{seq}", context.call_entry.0);
        let file_name = format!("{file_stem}.out");
        let rel_path = crate::project_state::session_output_recorded_path(session_id, &file_name);
        let abs_path =
            crate::project_state::session_output_file(workspace_root, session_id, &file_name);
        let spool_result = match OutputFileId::new(file_stem) {
            Ok(id) => save_spool_with_cap(SaveSpoolSpec {
                spool_path: &abs_path,
                bytes: raw_output.as_bytes(),
                cap: SpoolCap::external_default(),
                recorder: context.output,
                output_file_id: &id,
                recorded_path: &rel_path,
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
        (Some(raw_output), None, None, false)
    };
    ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: call.call_id.clone(),
        tool_name: name.to_owned(),
        operation: call.arguments.clone(),
        execution_outcome: ExecutionOutcome::Completed,
        effect_outcome: EffectOutcome::None,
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

fn rejected_result(call: &ToolCall, name: &str, message: &str) -> ToolResult {
    ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: call.call_id.clone(),
        tool_name: name.to_owned(),
        operation: call.arguments.clone(),
        execution_outcome: ExecutionOutcome::Rejected,
        effect_outcome: EffectOutcome::None,
        termination: None,
        exit_code: None,
        bounded_output: Some(message.to_owned()),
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

fn failed_result(call: &ToolCall, name: &str, message: &str, side_effect_ran: bool) -> ToolResult {
    ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: call.call_id.clone(),
        tool_name: name.to_owned(),
        operation: call.arguments.clone(),
        execution_outcome: ExecutionOutcome::Failed,
        effect_outcome: if side_effect_ran {
            EffectOutcome::Possible
        } else {
            EffectOutcome::None
        },
        termination: None,
        exit_code: None,
        bounded_output: Some(message.to_owned()),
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
