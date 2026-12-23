use crate::tools::ExecutionLocation;

use crate::{
    provider::ToolCall,
    tools::results::{
        EffectOutcome, ExecutionOutcome, FileWrite, Omission, OutputFileReference, ToolResult,
    },
};

pub(crate) fn rejected(call: &ToolCall, operation: String, message: String) -> ToolResult {
    result(
        call,
        EditResultSpec {
            operation,
            execution_outcome: ExecutionOutcome::Rejected,
            effect_outcome: EffectOutcome::None,
            bounded_output: Some(message),
            omission: None,
            files: None,
            edit_mode: None,
            output_file: None,
            output_unavailable: false,
        },
    )
}

pub(crate) fn failed(call: &ToolCall, operation: String, message: String) -> ToolResult {
    result(
        call,
        EditResultSpec {
            operation,
            execution_outcome: ExecutionOutcome::Failed,
            effect_outcome: EffectOutcome::None,
            bounded_output: Some(message),
            omission: None,
            files: None,
            edit_mode: None,
            output_file: None,
            output_unavailable: false,
        },
    )
}

pub(crate) struct CommittedEditResult<'a> {
    pub operation: String,
    pub mode: &'a str,
    pub files: Vec<FileWrite>,
    pub diff: Option<String>,
    pub omission: Option<Omission>,
    pub output_file: Option<OutputFileReference>,
    pub output_unavailable: bool,
}

pub(crate) fn committed(call: &ToolCall, spec: CommittedEditResult<'_>) -> ToolResult {
    let CommittedEditResult {
        operation,
        mode,
        files,
        diff,
        omission,
        output_file,
        output_unavailable,
    } = spec;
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
        EditResultSpec {
            operation,
            execution_outcome: execution,
            effect_outcome: effect,
            bounded_output: diff,
            omission,
            files: Some(files),
            edit_mode: Some(mode.to_owned()),
            output_file,
            output_unavailable,
        },
    )
}

struct EditResultSpec {
    operation: String,
    execution_outcome: ExecutionOutcome,
    effect_outcome: EffectOutcome,
    bounded_output: Option<String>,
    omission: Option<Omission>,
    files: Option<Vec<FileWrite>>,
    edit_mode: Option<String>,
    output_file: Option<OutputFileReference>,
    output_unavailable: bool,
}

fn result(call: &ToolCall, spec: EditResultSpec) -> ToolResult {
    ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: call.call_id.clone(),
        tool_name: call.tool_name.clone(),
        operation: spec.operation,
        execution_outcome: spec.execution_outcome,
        effect_outcome: spec.effect_outcome,
        termination: None,
        exit_code: None,
        bounded_output: spec.bounded_output,
        omission: spec.omission,
        output_file: spec.output_file,
        output_unavailable: spec.output_unavailable,
        served: None,
        files: spec.files,
        edit_mode: spec.edit_mode,
        image: None,
        task: None,
        child: None,
    }
}
