mod bash_arguments;
mod bash_execution;
mod bash_result;

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use rust_i18n::t;

use crate::{
    project_state::{session_output_directory, session_output_recorded_path},
    provider::ToolCall,
    session_store::OutputFileId,
};

use super::{
    Action, CommandAction, Decision,
    output_bounds::{DEFAULT_OUTPUT_LIMITS, bound_output},
    tool::{Tool, ToolCallContext},
    tool_result::{EffectOutcome, ExecutionOutcome, ToolResult},
};

use super::strings::TASK_FAILED;

pub const DEFAULT_TIMEOUT_SECONDS: u64 = 120;

pub struct BashTool {
    workspace_root: PathBuf,
    session_id: String,
}

impl BashTool {
    pub fn new(workspace_root: &Path, session_id: &str) -> Self {
        Self {
            workspace_root: workspace_root.to_path_buf(),
            session_id: session_id.to_owned(),
        }
    }
}

#[async_trait::async_trait]
impl Tool for BashTool {
    fn name(&self) -> &str {
        "bash"
    }

    async fn execute(&mut self, call: &ToolCall, context: &mut ToolCallContext<'_>) -> ToolResult {
        let arguments = match bash_arguments::parse_arguments(&call.arguments) {
            Ok(arguments) => arguments,
            Err(error) => return rejected_result(call, call.arguments.clone(), error.message()),
        };
        let action = Action::Command(CommandAction {
            command: arguments.command.clone(),
            working_directory: self.workspace_root.clone(),
        });
        let decision = context
            .approval
            .authorize(&action, context.store, context.call_entry, context.now)
            .await;
        if let Decision::Denied { reason } = decision {
            return rejected_result(call, arguments.command.clone(), reason);
        }
        let timeout = arguments
            .timeout_seconds
            .map(Duration::from_secs)
            .unwrap_or(Duration::from_secs(DEFAULT_TIMEOUT_SECONDS));
        let file_stem = format!("bash-{}", context.call_entry.0);
        let file_name = format!("{file_stem}.log");
        let spool_path =
            session_output_directory(&self.workspace_root, &self.session_id).join(&file_name);
        let command = arguments.command.clone();
        let working_directory = self.workspace_root.clone();
        let interrupt = std::sync::Arc::clone(&context.interrupt);
        let mut run = match tokio::task::spawn_blocking(move || {
            bash_execution::run_command(
                &command,
                &working_directory,
                timeout,
                &interrupt,
                &spool_path,
                DEFAULT_OUTPUT_LIMITS,
            )
        })
        .await
        {
            Ok(run) => run,
            Err(_) => {
                return rejected_result(
                    call,
                    arguments.command.clone(),
                    t!(TASK_FAILED).to_string(),
                );
            }
        };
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
                        .finish(context.store, &id, &recorded_path, context.now)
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
        bash_result::from_run(call, &arguments, run, bounded, output_file)
    }
}

fn rejected_result(call: &ToolCall, operation: String, message: String) -> ToolResult {
    ToolResult {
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
    }
}
