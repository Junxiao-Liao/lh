use std::{path::PathBuf, sync::Arc};

use serde_json::{Map, Value as Json, json};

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
    tools::{
        DEFAULT_OUTPUT_LIMITS, ExternalOutput, PathWriteLocks, Tool, ToolCallContext, ToolResult,
    },
};

const PAGE_TEXT_FIELDS: [&str; 2] = ["text", "content"];

pub(crate) struct ExtensionTool {
    extension_name: String,
    runtime: Arc<ExtensionRuntime>,
    registration: ToolRegistration,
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
        let (text, result) = match self
            .runtime
            .dispatch("tool-call", payload, &mut dispatcher, &cancel)
            .await
        {
            Ok(value) => (
                output_text(value),
                ToolResult::completed(call, String::new()),
            ),
            Err(error) => (
                error.to_string(),
                ToolResult::failed(call, String::new(), dispatcher.side_effect_ran()),
            ),
        };
        ExternalOutput {
            text,
            file_prefix: "ext-tool",
            workspace_root: &self.workspace_root,
            session_id: &self.session_id,
        }
        .attach_to(result, context)
        .await
    }
}

fn output_text(value: Json) -> String {
    match value {
        Json::String(text) => text,
        Json::Null => String::new(),
        Json::Object(mut fields) => match take_page_text(&mut fields) {
            Some(text) => format!("{}\n\n{text}", Json::Object(fields)),
            None => json_text(&Json::Object(fields)),
        },
        other => json_text(&other),
    }
}

fn take_page_text(fields: &mut Map<String, Json>) -> Option<String> {
    let key = PAGE_TEXT_FIELDS
        .into_iter()
        .find(|key| matches!(fields.get(*key), Some(Json::String(text)) if !text.is_empty()))?;
    match fields.remove(key) {
        Some(Json::String(text)) => Some(text),
        _ => None,
    }
}

fn json_text(value: &Json) -> String {
    let line = value.to_string();
    if line.len() as u64 <= DEFAULT_OUTPUT_LIMITS.max_bytes {
        return line;
    }
    serde_json::to_string_pretty(value).unwrap_or(line)
}
