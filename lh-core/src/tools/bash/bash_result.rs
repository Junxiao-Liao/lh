use crate::tools::ExecutionLocation;

use rust_i18n::t;

use crate::{
    provider::ToolCall,
    session_events::{TaskDisposition, TaskId, TaskState},
    tools::{
        results::{
            BoundedOutput, EffectOutcome, ExecutionOutcome, OutputFileReference, TaskReport,
            Termination, ToolResult,
        },
        strings::{BASH_LIMIT_HINT, START_FAILED},
    },
};

use super::{
    bash_arguments::BashArguments,
    bash_execution::{RawExit, RawRun},
};

pub(super) fn from_run(
    call: &ToolCall,
    arguments: &BashArguments,
    run: &RawRun,
    bounded: BoundedOutput,
    output_file: Option<OutputFileReference>,
) -> ToolResult {
    let (execution_outcome, effect_outcome, termination, exit_code) = match run.exit {
        RawExit::Exited { code } => (
            ExecutionOutcome::Completed,
            EffectOutcome::Unknown,
            None,
            Some(code),
        ),
        RawExit::TimedOut { seconds } => (
            ExecutionOutcome::Failed,
            EffectOutcome::Possible,
            Some(Termination::TimedOut { seconds }),
            None,
        ),
        RawExit::Interrupted { started: true } => (
            ExecutionOutcome::Failed,
            EffectOutcome::Possible,
            Some(Termination::Interrupted),
            None,
        ),
        RawExit::Interrupted { started: false } => (
            ExecutionOutcome::Rejected,
            EffectOutcome::None,
            Some(Termination::Interrupted),
            None,
        ),
        RawExit::Signaled { signal } => (
            ExecutionOutcome::Unknown,
            EffectOutcome::Possible,
            Some(Termination::Signaled { signal }),
            None,
        ),
        RawExit::Unobserved => (
            ExecutionOutcome::Unknown,
            EffectOutcome::Possible,
            None,
            None,
        ),
        RawExit::SpawnFailed { .. } => (ExecutionOutcome::Failed, EffectOutcome::None, None, None),
    };
    let bounded_output = match &run.exit {
        RawExit::SpawnFailed { source } => {
            Some(t!(START_FAILED, source = source.to_string().as_str()).to_string())
        }
        RawExit::TimedOut { .. } if arguments.timeout_seconds.is_none() => Some(
            bounded
                .text
                .into_iter()
                .chain([t!(BASH_LIMIT_HINT).into_owned()])
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        _ => bounded.text,
    };
    ToolResult {
        operation: arguments.command.clone(),
        termination,
        exit_code,
        bounded_output,
        omission: bounded.omission,
        output_file,
        output_unavailable: run.spool_failed,
        ..ToolResult::new(call, execution_outcome, effect_outcome)
    }
}

pub(super) struct RunningBashResult<'a> {
    pub command: &'a str,
    pub location: ExecutionLocation,
    pub notice: String,
    pub task_id: TaskId,
    pub disposition: TaskDisposition,
    pub state: TaskState,
    pub output_file: Option<OutputFileReference>,
}

pub(super) fn running(call: &ToolCall, spec: RunningBashResult<'_>) -> ToolResult {
    let RunningBashResult {
        command,
        location,
        notice,
        task_id,
        disposition,
        state,
        output_file,
    } = spec;
    ToolResult {
        execution_location: location,
        operation: command.to_owned(),
        bounded_output: Some(notice),
        output_file,
        task: Some(TaskReport {
            task_id,
            disposition,
            state,
            exit_code: None,
            next_cursor: None,
        }),
        ..ToolResult::new(call, ExecutionOutcome::Running, EffectOutcome::Unknown)
    }
}

pub(super) fn failed_start(
    call: &ToolCall,
    command: &str,
    location: ExecutionLocation,
    exit: RawExit,
) -> ToolResult {
    let run = RawRun {
        tail: crate::tools::results::OutputTail::new(crate::tools::results::DEFAULT_OUTPUT_LIMITS),
        exit,
        spool: None,
        spool_failed: false,
    };
    let mut result = from_run(
        call,
        &BashArguments {
            action: super::bash_arguments::BashAction::Run,
            command: command.to_owned(),
            timeout_seconds: None,
            disposition: super::bash_arguments::RunDisposition::Background,
            description: None,
            task_id: None,
            cursor: None,
        },
        &run,
        BoundedOutput {
            text: None,
            omission: None,
        },
        None,
    );
    result.execution_location = location;
    result
}

pub(super) struct QueryBashResult {
    pub location: ExecutionLocation,
    pub task_id: TaskId,
    pub disposition: TaskDisposition,
    pub state: TaskState,
    pub exit_code: Option<i32>,
    pub output: Option<String>,
    pub next_cursor: u64,
    pub output_file: Option<OutputFileReference>,
    pub output_unavailable: bool,
}

pub(super) fn query(call: &ToolCall, spec: QueryBashResult) -> ToolResult {
    let QueryBashResult {
        location,
        task_id,
        disposition,
        state,
        exit_code,
        output,
        next_cursor,
        output_file,
        output_unavailable,
    } = spec;
    ToolResult {
        execution_location: location,
        operation: t!(
            super::super::strings::BASH_QUERY_OPERATION,
            task_id = task_id.as_str()
        )
        .to_string(),
        exit_code,
        bounded_output: output,
        output_file,
        output_unavailable,
        task: Some(TaskReport {
            task_id,
            disposition,
            state,
            exit_code,
            next_cursor: Some(next_cursor),
        }),
        ..ToolResult::new(call, ExecutionOutcome::Completed, EffectOutcome::None)
    }
}
