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
        strings::START_FAILED,
    },
};

use super::{
    bash_arguments::BashArguments,
    bash_execution::{RawExit, RawRun},
};

pub fn from_run(
    call: &ToolCall,
    arguments: &BashArguments,
    run: RawRun,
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
        RawExit::Denied { .. } => (ExecutionOutcome::Rejected, EffectOutcome::None, None, None),
    };
    let bounded_output = match &run.exit {
        RawExit::SpawnFailed { source } => {
            Some(t!(START_FAILED, source = source.to_string().as_str()).to_string())
        }
        RawExit::Denied { reason } => Some(reason.clone()),
        _ => bounded.text,
    };
    ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: call.call_id.clone(),
        tool_name: call.tool_name.clone(),
        operation: arguments.command.clone(),
        execution_outcome,
        effect_outcome,
        termination,
        exit_code,
        bounded_output,
        omission: bounded.omission,
        output_file,
        output_unavailable: run.spool_failed,
        served: None,
        files: None,
        edit_mode: None,
        image: None,
        task: None,
        child: None,
    }
}

/// A background, monitor or detached start: the command keeps running and the
/// result carries the task facts instead of an exit.
#[allow(clippy::too_many_arguments)]
pub fn running(
    call: &ToolCall,
    command: &str,
    location: ExecutionLocation,
    notice: String,
    task_id: TaskId,
    disposition: TaskDisposition,
    state: TaskState,
    output_file: Option<OutputFileReference>,
) -> ToolResult {
    ToolResult {
        execution_location: location,
        call_id: call.call_id.clone(),
        tool_name: call.tool_name.clone(),
        operation: command.to_owned(),
        execution_outcome: ExecutionOutcome::Running,
        effect_outcome: EffectOutcome::Unknown,
        termination: None,
        exit_code: None,
        bounded_output: Some(notice),
        omission: None,
        output_file,
        output_unavailable: false,
        served: None,
        files: None,
        edit_mode: None,
        image: None,
        task: Some(TaskReport {
            task_id,
            disposition,
            state,
            exit_code: None,
            next_cursor: None,
        }),
        child: None,
    }
}

/// A background spawn that never ran: report its end directly.
pub fn failed_start(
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
        run,
        BoundedOutput {
            text: None,
            omission: None,
        },
        None,
    );
    result.execution_location = location;
    result
}

/// A task query: the state plus the output served since the cursor.
#[allow(clippy::too_many_arguments)]
pub fn query(
    call: &ToolCall,
    location: ExecutionLocation,
    task_id: TaskId,
    disposition: TaskDisposition,
    state: TaskState,
    exit_code: Option<i32>,
    output: Option<String>,
    next_cursor: u64,
    output_file: Option<OutputFileReference>,
    output_unavailable: bool,
) -> ToolResult {
    ToolResult {
        execution_location: location,
        call_id: call.call_id.clone(),
        tool_name: call.tool_name.clone(),
        operation: t!(
            super::super::strings::BASH_QUERY_OPERATION,
            task_id = task_id.as_str()
        )
        .to_string(),
        execution_outcome: ExecutionOutcome::Completed,
        effect_outcome: EffectOutcome::None,
        termination: None,
        exit_code,
        bounded_output: output,
        omission: None,
        output_file,
        output_unavailable,
        served: None,
        files: None,
        edit_mode: None,
        image: None,
        task: Some(TaskReport {
            task_id,
            disposition,
            state,
            exit_code,
            next_cursor: Some(next_cursor),
        }),
        child: None,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use crate::{
        provider::ToolCall,
        tools::{
            DEFAULT_OUTPUT_LIMITS, OutputTail, Termination,
            bash::bash_arguments::BashArguments,
            bash::bash_execution::RawExit,
            results::{EffectOutcome, ExecutionOutcome, OutputFileId},
        },
    };

    use super::*;

    fn call() -> ToolCall {
        ToolCall {
            call_id: "call-1".into(),
            tool_name: "bash".into(),
            arguments: "{}".into(),
        }
    }

    fn arguments() -> BashArguments {
        BashArguments {
            action: super::super::bash_arguments::BashAction::Run,
            command: "cargo test".into(),
            timeout_seconds: None,
            disposition: super::super::bash_arguments::RunDisposition::Foreground,
            description: None,
            task_id: None,
            cursor: None,
        }
    }

    fn run(exit: RawExit) -> RawRun {
        RawRun {
            tail: OutputTail::new(DEFAULT_OUTPUT_LIMITS),
            exit,
            spool: None,
            spool_failed: false,
        }
    }

    fn bounded() -> BoundedOutput {
        BoundedOutput {
            text: Some("test result: ok".into()),
            omission: None,
        }
    }

    fn output_file() -> OutputFileReference {
        OutputFileReference {
            output_file_id: OutputFileId::new("bash-1").unwrap(),
            path: ".agents/sessions/s1/bash-1.log".into(),
        }
    }

    #[test]
    fn an_exited_command_claims_no_effect_knowledge() {
        let result = from_run(
            &call(),
            &arguments(),
            run(RawExit::Exited { code: 0 }),
            bounded(),
            None,
        );
        assert_eq!(result.execution_outcome, ExecutionOutcome::Completed);
        assert_eq!(result.effect_outcome, EffectOutcome::Unknown);
        assert_eq!(result.exit_code, Some(0));
        assert_eq!(result.termination, None);
        assert_eq!(result.operation, "cargo test");
        assert_eq!(result.call_id, "call-1");
        assert_eq!(result.bounded_output.as_deref(), Some("test result: ok"));
    }

    #[test]
    fn a_timeout_reports_a_possible_effect() {
        let result = from_run(
            &call(),
            &arguments(),
            run(RawExit::TimedOut { seconds: 5 }),
            bounded(),
            Some(output_file()),
        );
        assert_eq!(result.execution_outcome, ExecutionOutcome::Failed);
        assert_eq!(result.effect_outcome, EffectOutcome::Possible);
        assert_eq!(
            result.termination,
            Some(Termination::TimedOut { seconds: 5 })
        );
        assert_eq!(result.exit_code, None);
        assert_eq!(
            result.output_file.as_ref().unwrap().path,
            ".agents/sessions/s1/bash-1.log"
        );
    }

    #[test]
    fn an_interrupt_after_start_reports_a_possible_effect() {
        let result = from_run(
            &call(),
            &arguments(),
            run(RawExit::Interrupted { started: true }),
            bounded(),
            None,
        );
        assert_eq!(result.execution_outcome, ExecutionOutcome::Failed);
        assert_eq!(result.effect_outcome, EffectOutcome::Possible);
        assert_eq!(result.termination, Some(Termination::Interrupted));
    }

    #[test]
    fn an_interrupt_before_start_changed_nothing() {
        let result = from_run(
            &call(),
            &arguments(),
            run(RawExit::Interrupted { started: false }),
            BoundedOutput {
                text: None,
                omission: None,
            },
            None,
        );
        assert_eq!(result.execution_outcome, ExecutionOutcome::Rejected);
        assert_eq!(result.effect_outcome, EffectOutcome::None);
        assert_eq!(result.termination, Some(Termination::Interrupted));
        assert_eq!(result.bounded_output, None);
    }

    #[test]
    fn an_external_signal_kill_records_the_signal_and_leaves_the_outcome_unknown() {
        let result = from_run(
            &call(),
            &arguments(),
            run(RawExit::Signaled { signal: 9 }),
            bounded(),
            None,
        );
        assert_eq!(result.execution_outcome, ExecutionOutcome::Unknown);
        assert_eq!(result.effect_outcome, EffectOutcome::Possible);
        assert_eq!(
            result.termination,
            Some(Termination::Signaled { signal: 9 })
        );
        assert_eq!(result.exit_code, None);
    }

    #[test]
    fn an_unobserved_exit_leaves_the_outcome_unknown_without_a_termination() {
        let result = from_run(
            &call(),
            &arguments(),
            run(RawExit::Unobserved),
            bounded(),
            None,
        );
        assert_eq!(result.execution_outcome, ExecutionOutcome::Unknown);
        assert_eq!(result.effect_outcome, EffectOutcome::Possible);
        assert_eq!(result.termination, None);
        assert_eq!(result.exit_code, None);
    }

    #[test]
    fn a_failed_spawn_changed_nothing_and_names_the_reason() {
        let result = from_run(
            &call(),
            &arguments(),
            run(RawExit::SpawnFailed {
                source: std::io::Error::other("no such directory"),
            }),
            BoundedOutput {
                text: None,
                omission: None,
            },
            None,
        );
        assert_eq!(result.execution_outcome, ExecutionOutcome::Failed);
        assert_eq!(result.effect_outcome, EffectOutcome::None);
        assert_eq!(result.exit_code, None);
        assert!(
            result
                .bounded_output
                .as_deref()
                .unwrap()
                .starts_with("the command could not be started")
        );
    }
}
