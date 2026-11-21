//! An extension-registered tool: a `Tool` whose execution dispatches a tool-call
//! event to the extension VM and maps the handler's result to the ordinary tool
//! result shape. Its effects pass the approval gate through the dispatcher.

use crate::tools::ExecutionLocation;

use std::{path::PathBuf, sync::Arc};

use crate::{
    extensions::{
        capability::{
            effect::{EffectContext, EffectDispatcher},
            registration::ToolRegistration,
        },
        manifest::Primitive,
        scheme::sexpr::{self, Sexpr},
    },
    provider::ToolCall,
    tools::{EffectOutcome, ExecutionOutcome, PathWriteLocks, Tool, ToolCallContext, ToolResult},
};

use super::super::scheme::ExtensionRuntime;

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
        let arguments = serde_json::from_str(&call.arguments).unwrap_or(serde_json::Value::Null);
        let payload = Sexpr::List(vec![
            Sexpr::List(vec![
                Sexpr::symbol("tool-name"),
                Sexpr::string(&self.registration.name),
            ]),
            Sexpr::List(vec![
                Sexpr::symbol("arguments"),
                sexpr::from_json(&arguments),
            ]),
        ]);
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

fn result_from_value(call: &ToolCall, name: &str, value: &Sexpr) -> ToolResult {
    let items = value.as_list().unwrap_or(&[]);
    let tag = items.first().and_then(Sexpr::as_symbol);
    let message = items
        .get(1)
        .and_then(Sexpr::as_str)
        .unwrap_or_default()
        .to_owned();
    match tag {
        Some("ok") => ToolResult {
            execution_location: ExecutionLocation::Host,
            call_id: call.call_id.clone(),
            tool_name: name.to_owned(),
            operation: call.arguments.clone(),
            execution_outcome: ExecutionOutcome::Completed,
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
        },
        _ => failed_result(call, name, &message),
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
    }
}
