use crate::tools::ExecutionLocation;

use crate::{
    provider::ToolCall,
    tools::results::{
        EffectOutcome, ExecutionOutcome, FileWrite, Omission, OutputFileReference, ToolResult,
    },
};

pub fn rejected(call: &ToolCall, operation: String, message: String) -> ToolResult {
    result(
        call,
        operation,
        ExecutionOutcome::Rejected,
        EffectOutcome::None,
        Some(message),
        None,
        None,
        None,
        None,
        false,
    )
}

pub fn failed(call: &ToolCall, operation: String, message: String) -> ToolResult {
    result(
        call,
        operation,
        ExecutionOutcome::Failed,
        EffectOutcome::None,
        Some(message),
        None,
        None,
        None,
        None,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn committed(
    call: &ToolCall,
    operation: String,
    mode: &str,
    files: Vec<FileWrite>,
    diff: Option<String>,
    omission: Option<Omission>,
    output_file: Option<OutputFileReference>,
    output_unavailable: bool,
) -> ToolResult {
    let all_committed = files.iter().all(|file| file.committed);
    let any_committed = files.iter().any(|file| file.committed);
    let execution = if all_committed {
        ExecutionOutcome::Completed
    } else {
        ExecutionOutcome::Failed
    };
    let effect = if all_committed {
        EffectOutcome::Committed
    } else if any_committed {
        EffectOutcome::Partial
    } else {
        EffectOutcome::None
    };
    result(
        call,
        operation,
        execution,
        effect,
        diff,
        omission,
        Some(files),
        Some(mode.to_owned()),
        output_file,
        output_unavailable,
    )
}

#[allow(clippy::too_many_arguments)]
fn result(
    call: &ToolCall,
    operation: String,
    execution_outcome: ExecutionOutcome,
    effect_outcome: EffectOutcome,
    bounded_output: Option<String>,
    omission: Option<Omission>,
    files: Option<Vec<FileWrite>>,
    edit_mode: Option<String>,
    output_file: Option<OutputFileReference>,
    output_unavailable: bool,
) -> ToolResult {
    ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: call.call_id.clone(),
        tool_name: call.tool_name.clone(),
        operation,
        execution_outcome,
        effect_outcome,
        termination: None,
        exit_code: None,
        bounded_output,
        omission,
        output_file,
        output_unavailable,
        served: None,
        files,
        edit_mode,
        image: None,
        task: None,
        child: None,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn call() -> ToolCall {
        ToolCall {
            call_id: "call-1".into(),
            tool_name: "edit".into(),
            arguments: "{}".into(),
        }
    }

    fn file(committed: bool) -> FileWrite {
        FileWrite {
            path: "a".into(),
            revision: "r".into(),
            committed,
        }
    }

    #[test]
    fn commit_outcomes_map_to_the_two_axes() {
        let all = committed(
            &call(),
            "a".into(),
            "exact",
            vec![file(true)],
            None,
            None,
            None,
            false,
        );
        assert_eq!(all.execution_outcome, ExecutionOutcome::Completed);
        assert_eq!(all.effect_outcome, EffectOutcome::Committed);
        assert_eq!(all.edit_mode.as_deref(), Some("exact"));
        let partial = committed(
            &call(),
            "a, b".into(),
            "exact",
            vec![file(true), file(false)],
            None,
            None,
            None,
            false,
        );
        assert_eq!(partial.execution_outcome, ExecutionOutcome::Failed);
        assert_eq!(partial.effect_outcome, EffectOutcome::Partial);
        let none = committed(
            &call(),
            "a".into(),
            "exact",
            vec![file(false)],
            None,
            None,
            None,
            false,
        );
        assert_eq!(none.effect_outcome, EffectOutcome::None);
    }
}
