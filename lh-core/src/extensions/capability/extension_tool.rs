//! An extension-registered tool: a `Tool` whose execution dispatches a tool-call
//! event to the extension state and maps the handler's result to the ordinary
//! tool result shape. Its effects pass the approval gate through the dispatcher.

use std::{path::PathBuf, sync::Arc};

use serde_json::{Value as Json, json};

use crate::{
    extensions::{
        capability::{
            effect::{EffectContext, EffectDispatcher},
            registration::ToolRegistration,
        },
        lua::ExtensionRuntime,
        manifest::Primitive,
    },
    provider::ToolCall,
    tools::{EffectOutcome, ExecutionLocation, ExecutionOutcome, PathWriteLocks, Tool, ToolCallContext, ToolResult},
};

pub struct ExtensionTool {
    runtime: Arc<ExtensionRuntime>,
    registration: ToolRegistration,
    declared: Vec<Primitive>,
    workspace_root: PathBuf,
    session_id: String,
    write_locks: PathWriteLocks,
}

impl ExtensionTool {
    pub fn new(
        runtime: Arc<ExtensionRuntime>,
        registration: ToolRegistration,
        declared: Vec<Primitive>,
        workspace_root: PathBuf,
        session_id: String,
        write_locks: PathWriteLocks,
    ) -> Self {
        Self {
            runtime,
            registration,
            declared,
            workspace_root,
            session_id,
            write_locks,
        }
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

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let arguments = serde_json::from_str(&call.arguments).unwrap_or(Json::Null);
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
            now: context.now,
            progress: context.progress.clone(),
            write_locks: self.write_locks.clone(),
        };
        let mut dispatcher = EffectDispatcher::new(self.declared.clone(), Some(effect_context));
        match self
            .runtime
            .dispatch("tool-call", payload, &mut dispatcher)
            .await
        {
            Ok(value) => result_from_value(call, &self.registration.name, &value),
            Err(error) => failed_result(call, &self.registration.name, &error.to_string()),
        }
    }
}

fn result_from_value(call: &ToolCall, name: &str, value: &Json) -> ToolResult {
    let output = match value {
        Json::String(text) => text.clone(),
        Json::Null => String::new(),
        other => other.to_string(),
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

fn failed_result(call: &ToolCall, name: &str, message: &str) -> ToolResult {
    ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: call.call_id.clone(),
        tool_name: name.to_owned(),
        operation: call.arguments.clone(),
        execution_outcome: ExecutionOutcome::Failed,
        effect_outcome: EffectOutcome::Possible,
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