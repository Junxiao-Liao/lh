use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use tokio::sync::oneshot::error::TryRecvError;

use crate::{
    provider::ToolCall,
    session_events::{TaskDisposition, TaskId, TaskState},
    tools::tasks::{BackgroundStart, ForegroundStart, TaskRegistry, TaskStart},
    tools::{
        Action, CommandAction, Decision, ExecutionLocation, OwnedBashRequest, RawExit, RawRun,
        Tool, ToolCallContext,
        bash::bash_executor::BashRequest,
        results::{
            DEFAULT_OUTPUT_LIMITS, EffectOutcome, ExecutionOutcome, OutputTail, ToolResult,
            bound_output,
        },
    },
};

use super::{
    bash_arguments::{self, BashAction, BashArguments, RunDisposition},
    bash_execution::CommandEnvironment,
    bash_result,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LongCommands {
    StopAtLimit,
    MoveToBackgroundAfter(Duration),
}

impl LongCommands {
    pub const fn move_to_background() -> Self {
        Self::MoveToBackgroundAfter(Duration::from_secs(120))
    }
}

const DETACH_POLL: Duration = Duration::from_millis(25);

pub struct BashTool {
    workspace_root: PathBuf,
    registry: Arc<TaskRegistry>,
    long_commands: LongCommands,
}

impl BashTool {
    pub fn new(
        workspace_root: &std::path::Path,
        registry: Arc<TaskRegistry>,
        long_commands: LongCommands,
    ) -> Self {
        Self {
            workspace_root: workspace_root.to_path_buf(),
            registry,
            long_commands,
        }
    }

    fn runs_too_long_for_foreground(&self, arguments: &BashArguments, started: Instant) -> bool {
        match self.long_commands {
            LongCommands::StopAtLimit => false,
            LongCommands::MoveToBackgroundAfter(patience) => {
                arguments.timeout_seconds.is_none() && started.elapsed() >= patience
            }
        }
    }

    fn time_limit(&self, arguments: &BashArguments) -> Option<Duration> {
        let limit_of_mode = || {
            let is_limited = self.long_commands == LongCommands::StopAtLimit
                && arguments.disposition == RunDisposition::Foreground;
            is_limited.then(|| self.registry.foreground_limit())
        };
        arguments
            .timeout_seconds
            .map(Duration::from_secs)
            .or_else(limit_of_mode)
    }

    fn task_id(&self, context: &ToolCallContext<'_>) -> TaskId {
        TaskId::trusted(format!("bash-{}", context.call_entry.0))
    }

    fn rejected_result(&self, call: &ToolCall, operation: String, message: String) -> ToolResult {
        ToolResult {
            execution_location: self.registry.location(),
            operation,
            bounded_output: Some(message),
            ..ToolResult::new(call, ExecutionOutcome::Rejected, EffectOutcome::None)
        }
    }
}

#[async_trait::async_trait]
impl Tool for BashTool {
    fn name(&self) -> &str {
        "bash"
    }

    fn description(&self) -> &str {
        crate::prompts::bash_tool_definition().description()
    }

    fn input_schema(&self) -> serde_json::Value {
        let definition = crate::prompts::bash_tool_definition();
        serde_json::json!({
            "type": "object",
            "properties": {
                "command": { "type": "string", "minLength": 1, "description": definition.param("command") },
                "timeout": { "type": "integer", "description": definition.param("timeout") },
                "disposition": { "type": "string", "enum": ["foreground", "background", "monitor"], "description": definition.param("disposition") },
                "description": { "type": "string", "description": definition.param("description") },
                "action": { "type": "string", "enum": ["run", "query"], "description": definition.param("action") },
                "task_id": { "type": "string", "minLength": 1, "description": definition.param("task_id") },
                "cursor": { "type": "integer", "description": definition.param("cursor") }
            },
            "additionalProperties": false,
            "anyOf": [
                { "type": "object", "required": ["command"] },
                {
                    "type": "object",
                    "properties": { "action": { "type": "string", "enum": ["query"] } },
                    "required": ["action", "task_id"]
                }
            ]
        })
    }

    fn execution_location(&self) -> ExecutionLocation {
        self.registry.location()
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let arguments = match bash_arguments::parse_arguments(&call.arguments) {
            Ok(arguments) => arguments,
            Err(error) => {
                return self.rejected_result(call, call.arguments.clone(), error.message());
            }
        };
        match arguments.action {
            BashAction::Query => self.query(call, &arguments).await,
            BashAction::Run => Box::pin(self.run(call, &arguments, context)).await,
        }
    }
}

impl BashTool {
    async fn run(
        &self,
        call: &ToolCall,
        arguments: &BashArguments,
        context: &ToolCallContext<'_>,
    ) -> ToolResult {
        let action = Action::Command(CommandAction {
            command: arguments.command.clone(),
            working_directory: self.workspace_root.clone(),
            location: self.registry.location(),
        });
        let decision = tokio::select! {
            biased;
            _ = context.cancel.cancelled() => {
                return crate::tools::interrupted_tool_result(call, self.registry.location());
            }
            decision = context.approval.authorize(&action, context.call_entry, context.now, &context.cancel) => {
                decision
            }
        };
        if let Decision::Denied { reason } = decision {
            return self.rejected_result(call, arguments.command.clone(), reason);
        }
        let review = BashRequest {
            command: arguments.command.clone(),
            working_directory: self.workspace_root.clone(),
            approval: context.approval,
            call_entry: context.call_entry,
            now: context.now,
            cancel: context.cancel.clone(),
        };
        let review_denial = tokio::select! {
            biased;
            _ = context.cancel.cancelled() => {
                return crate::tools::interrupted_tool_result(call, self.registry.location());
            }
            denial = self.registry.review(&review) => denial,
        };
        if let Some(reason) = review_denial {
            return self.rejected_result(call, arguments.command.clone(), reason);
        }
        let task_id = self.task_id(context);
        let progress = context.progress.clone();
        let request = OwnedBashRequest {
            command: arguments.command.clone(),
            working_directory: self.workspace_root.clone(),
            timeout: self.time_limit(arguments),
            interrupt: Arc::clone(&context.interrupt),
            cancel: context.cancel.clone(),
            spool_path: PathBuf::new(),
            limits: DEFAULT_OUTPUT_LIMITS,
            environment: CommandEnvironment::Inherited,
            progress: Arc::new(move |tail: &str| progress.progress(tail)),
            spool: None,
        };
        match arguments.disposition {
            RunDisposition::Foreground => {
                Box::pin(self.run_foreground(call, arguments, context, task_id, request)).await
            }
            disposition => {
                let task_disposition = match disposition {
                    RunDisposition::Monitor => TaskDisposition::Monitor,
                    _ => TaskDisposition::Background,
                };
                match Box::pin(self.registry.start_background(TaskStart {
                    task_id: task_id.clone(),
                    command: arguments.command.clone(),
                    description: arguments.description.clone(),
                    disposition: task_disposition,
                    request,
                    now: context.now,
                }))
                .await
                {
                    Ok(start) => self.background_result(call, arguments, start),
                    Err(error) => {
                        self.rejected_result(call, arguments.command.clone(), error.to_string())
                    }
                }
            }
        }
    }

    async fn run_foreground(
        &self,
        call: &ToolCall,
        arguments: &BashArguments,
        context: &ToolCallContext<'_>,
        task_id: TaskId,
        request: OwnedBashRequest,
    ) -> ToolResult {
        let handle = match self
            .registry
            .start_foreground(ForegroundStart {
                task_id: task_id.clone(),
                command: arguments.command.clone(),
                request,
            })
            .await
        {
            Ok(handle) => handle,
            Err(error) => {
                return self.rejected_result(call, arguments.command.clone(), error.to_string());
            }
        };
        let mut completion = Some(handle.completion);
        let started = Instant::now();
        loop {
            if let Some(control) = &handle.control
                && (control.detach_requested()
                    || self.runs_too_long_for_foreground(arguments, started))
                && let Some(receiver) = completion.take()
            {
                return self
                    .detach_foreground(call, arguments, &task_id, receiver, context.now)
                    .await;
            }
            match completion
                .as_mut()
                .map(tokio::sync::oneshot::Receiver::try_recv)
            {
                Some(Ok(run)) => {
                    return self
                        .finish_foreground_run(call, arguments, &task_id, run, context.now)
                        .await;
                }
                Some(Err(TryRecvError::Closed)) => {
                    let run = RawRun {
                        tail: OutputTail::new(DEFAULT_OUTPUT_LIMITS),
                        exit: RawExit::Unobserved,
                        spool: None,
                        spool_failed: false,
                    };
                    return self
                        .finish_foreground_run(call, arguments, &task_id, run, context.now)
                        .await;
                }
                Some(Err(TryRecvError::Empty)) | None => {
                    tokio::select! {
                        biased;
                        _ = context.cancel.cancelled() => {
                            if let Some(control) = &handle.control {
                                control.kill();
                            }
                            if let Some(receiver) = completion.take()
                                && let Ok(Ok(run)) = tokio::time::timeout(
                                    Duration::from_secs(2),
                                    receiver,
                                )
                                .await
                            {
                                return self
                                    .finish_foreground_run(call, arguments, &task_id, run, context.now)
                                    .await;
                            }
                            self.registry.take_live(&task_id);
                            return crate::tools::interrupted_tool_result(
                                call,
                                self.registry.location(),
                            );
                        }
                        _ = tokio::time::sleep(DETACH_POLL) => {}
                    }
                }
            }
        }
    }

    async fn detach_foreground(
        &self,
        call: &ToolCall,
        arguments: &BashArguments,
        task_id: &TaskId,
        receiver: tokio::sync::oneshot::Receiver<RawRun>,
        now: crate::store::TimestampMs,
    ) -> ToolResult {
        match self
            .registry
            .detach_foreground(task_id, receiver, now)
            .await
        {
            Ok(start) => {
                let notice = rust_i18n::t!(
                    super::super::strings::BASH_TASK_DETACHED,
                    task_id = task_id.as_str(),
                    label = arguments.command.as_str()
                )
                .to_string();
                bash_result::running(
                    call,
                    bash_result::RunningBashResult {
                        command: &arguments.command,
                        location: self.registry.location(),
                        notice,
                        task_id: start.task_id,
                        disposition: TaskDisposition::Background,
                        state: start.state,
                        output_file: start.output_file,
                    },
                )
            }
            Err(error) => self.rejected_result(call, arguments.command.clone(), error.to_string()),
        }
    }

    async fn finish_foreground_run(
        &self,
        call: &ToolCall,
        arguments: &BashArguments,
        task_id: &TaskId,
        mut run: RawRun,
        now: crate::store::TimestampMs,
    ) -> ToolResult {
        let output_file = self
            .registry
            .release_foreground(task_id, &mut run, now)
            .await;
        let bounded = bound_output(
            run.tail.window(),
            run.tail.window_starts_mid_line(),
            run.tail.total_bytes(),
            run.tail.total_lines(),
            &DEFAULT_OUTPUT_LIMITS,
        );
        let mut result = bash_result::from_run(call, arguments, &run, bounded, output_file);
        result.execution_location = self.registry.location();
        result
    }

    fn background_result(
        &self,
        call: &ToolCall,
        arguments: &BashArguments,
        start: BackgroundStart,
    ) -> ToolResult {
        if let Some(exit) = start.failure {
            return bash_result::failed_start(
                call,
                &arguments.command,
                self.registry.location(),
                exit,
            );
        }
        let disposition = match arguments.disposition {
            RunDisposition::Monitor => TaskDisposition::Monitor,
            _ => TaskDisposition::Background,
        };
        let label = arguments
            .description
            .clone()
            .unwrap_or_else(|| arguments.command.clone());
        let notice = match (start.state, disposition) {
            (TaskState::Queued, _) => rust_i18n::t!(
                super::super::strings::BASH_TASK_QUEUED,
                task_id = start.task_id.as_str(),
                label = label.as_str()
            ),
            (_, TaskDisposition::Monitor) => rust_i18n::t!(
                super::super::strings::BASH_MONITOR_STARTED,
                task_id = start.task_id.as_str(),
                label = label.as_str()
            ),
            _ => rust_i18n::t!(
                super::super::strings::BASH_TASK_STARTED,
                task_id = start.task_id.as_str(),
                label = label.as_str()
            ),
        }
        .to_string();
        bash_result::running(
            call,
            bash_result::RunningBashResult {
                command: &arguments.command,
                location: self.registry.location(),
                notice,
                task_id: start.task_id,
                disposition,
                state: start.state,
                output_file: start.output_file,
            },
        )
    }

    async fn query(&self, call: &ToolCall, arguments: &BashArguments) -> ToolResult {
        let Some(Ok(task_id)) = arguments.task_id.as_deref().map(TaskId::new) else {
            return self.rejected_result(
                call,
                call.arguments.clone(),
                rust_i18n::t!(super::super::strings::BASH_TASK_ID_STRING).to_string(),
            );
        };
        let cursor = arguments.cursor.unwrap_or(0);
        match self.registry.query(&task_id, cursor).await {
            Ok(query) => {
                let output = query.output.filter(|text| !text.is_empty()).or_else(|| {
                    Some(
                        rust_i18n::t!(super::super::strings::BASH_QUERY_EMPTY, cursor = cursor)
                            .to_string(),
                    )
                });
                bash_result::query(
                    call,
                    bash_result::QueryBashResult {
                        location: self.registry.location(),
                        task_id: query.record.task_id,
                        disposition: query.record.disposition,
                        state: query.record.state,
                        exit_code: query.record.exit_code,
                        output,
                        next_cursor: query.next_cursor,
                        output_file: query.output_file,
                        output_unavailable: query.output_unavailable,
                    },
                )
            }
            Err(error) => {
                self.rejected_result(call, task_id.as_str().to_owned(), error.to_string())
            }
        }
    }
}
