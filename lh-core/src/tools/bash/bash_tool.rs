use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use crate::{
    project_state::{session_output_directory, session_output_recorded_path},
    provider::ToolCall,
    tools::{
        Action, CommandAction, Decision, ExecutionLocation, Tool, ToolCallContext,
        bash::bash_executor::{BashExecutor, BashRequest, HostBashExecutor},
        results::{
            DEFAULT_OUTPUT_LIMITS, EffectOutcome, ExecutionOutcome, OutputFileId, ToolResult,
            bound_output,
        },
    },
};

use super::{bash_arguments, bash_execution::CommandEnvironment, bash_result};

pub const DEFAULT_TIMEOUT_SECONDS: u64 = 120;

pub struct BashTool {
    workspace_root: PathBuf,
    session_id: String,
    executor: Arc<dyn BashExecutor>,
}

impl BashTool {
    /// A host-executing bash tool (the slim release and host-side tests).
    pub fn new(workspace_root: &Path, session_id: &str) -> Self {
        Self::with_executor(workspace_root, session_id, Arc::new(HostBashExecutor))
    }

    pub fn with_executor(
        workspace_root: &Path,
        session_id: &str,
        executor: Arc<dyn BashExecutor>,
    ) -> Self {
        Self {
            workspace_root: workspace_root.to_path_buf(),
            session_id: session_id.to_owned(),
            executor,
        }
    }
}

#[async_trait::async_trait]
impl Tool for BashTool {
    fn name(&self) -> &str {
        "bash"
    }

    fn description(&self) -> &str {
        "Run a shell command in the workspace and return its bounded output."
    }

    fn input_schema(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "command": { "type": "string" },
                "timeout": { "type": "number" }
            },
            "required": ["command"]
        })
    }

    fn execution_location(&self) -> ExecutionLocation {
        self.executor.location()
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let arguments = match bash_arguments::parse_arguments(&call.arguments) {
            Ok(arguments) => arguments,
            Err(error) => return self.rejected_result(call, call.arguments.clone(), error.message()),
        };
        let action = Action::Command(CommandAction {
            command: arguments.command.clone(),
            working_directory: self.workspace_root.clone(),
            location: self.executor.location(),
        });
        let decision = context
            .approval
            .authorize(&action, context.call_entry, context.now)
            .await;
        if let Decision::Denied { reason } = decision {
            return self.rejected_result(call, arguments.command.clone(), reason);
        }
        let timeout = arguments
            .timeout_seconds
            .map(Duration::from_secs)
            .unwrap_or(Duration::from_secs(DEFAULT_TIMEOUT_SECONDS));
        let file_stem = format!("bash-{}", context.call_entry.0);
        let file_name = format!("{file_stem}.log");
        let spool_path =
            session_output_directory(&self.workspace_root, &self.session_id).join(&file_name);
        let progress = context.progress.clone();
        let request = BashRequest {
            command: arguments.command.clone(),
            working_directory: self.workspace_root.clone(),
            timeout,
            interrupt: Arc::clone(&context.interrupt),
            spool_path,
            limits: DEFAULT_OUTPUT_LIMITS,
            environment: CommandEnvironment::Inherited,
            progress: Arc::new(move |tail: &str| progress.progress(tail)),
            approval: context.approval,
            call_entry: context.call_entry,
            now: context.now,
        };
        let mut run = self.executor.run(request).await;
        let bounded = bound_output(
            run.tail.window(),
            run.tail.window_starts_mid_line(),
            run.tail.total_bytes(),
            run.tail.total_lines(),
            &DEFAULT_OUTPUT_LIMITS,
        );
        let output_file = match run.spool.take() {
            Some(spool) => match OutputFileId::new(&file_stem) {
                Ok(id) => {
                    let recorded_path = session_output_recorded_path(&self.session_id, &file_name);
                    match spool
                        .finish(context.output, &id, &recorded_path, context.now)
                        .await
                    {
                        Ok(reference) => Some(reference),
                        Err(_) => {
                            run.spool_failed = true;
                            None
                        }
                    }
                }
                Err(_) => {
                    run.spool_failed = true;
                    None
                }
            },
            None => None,
        };
        let mut result = bash_result::from_run(call, &arguments, run, bounded, output_file);
        result.execution_location = self.executor.location();
        result
    }
}

impl BashTool {
    fn rejected_result(&self, call: &ToolCall, operation: String, message: String) -> ToolResult {
        ToolResult {
            execution_location: self.executor.location(),
            call_id: call.call_id.clone(),
            tool_name: call.tool_name.clone(),
            operation,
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
        }
    }
}