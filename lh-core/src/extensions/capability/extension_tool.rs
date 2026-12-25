use std::{path::PathBuf, sync::Arc};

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
    session_events::{EventSink, ToolRole},
    tools::{ExternalOutput, PathWriteLocks, Tool, ToolCallContext, ToolResult},
};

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
                return ToolResult::rejected(
                    call,
                    rust_i18n::t!(
                        crate::extensions::strings::TOOL_INVALID_JSON,
                        tool = self.registration.name.as_str(),
                        error = error.to_string()
                    )
                    .to_string(),
                );
            }
        };
        let payload = json!({
            "tool-name": self.registration.name,
            "arguments": arguments,
        });
        let effect_context = EffectContext {
            approver: context.approval,
            role: self.registration.role,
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
                ExternalOutput {
                    text: output_text(value),
                    file_prefix: "ext-tool",
                    workspace_root: &self.workspace_root,
                    session_id: &self.session_id,
                }
                .attach_to(ToolResult::completed(call, String::new()), context)
                .await
            }
            Err(error) => ToolResult::failed(call, error.to_string(), dispatcher.side_effect_ran()),
        }
    }
}

fn output_text(value: Json) -> String {
    match value {
        Json::String(text) => text,
        Json::Null => String::new(),
        other => other.to_string(),
    }
}
