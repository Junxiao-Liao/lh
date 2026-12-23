use crate::tools::ExecutionLocation;

use crate::{
    provider::ToolCall,
    tools::results::{
        EffectOutcome, ExecutionOutcome, ImageRecord, Omission, OutputFileReference, ServedFile,
        ToolResult,
    },
};

pub(super) fn rejected(call: &ToolCall, operation: String, message: String) -> ToolResult {
    base(
        call,
        ReadResultBase {
            operation,
            execution_outcome: ExecutionOutcome::Rejected,
            bounded_output: Some(message),
            omission: None,
            served: None,
            image: None,
            output_file: None,
            output_unavailable: false,
        },
    )
}

pub(super) fn failed(call: &ToolCall, operation: String, message: String) -> ToolResult {
    base(
        call,
        ReadResultBase {
            operation,
            execution_outcome: ExecutionOutcome::Failed,
            bounded_output: Some(message),
            omission: None,
            served: None,
            image: None,
            output_file: None,
            output_unavailable: false,
        },
    )
}

pub(super) fn record(call: &ToolCall, operation: String, message: String) -> ToolResult {
    base(
        call,
        ReadResultBase {
            operation,
            execution_outcome: ExecutionOutcome::Completed,
            bounded_output: Some(message),
            omission: None,
            served: None,
            image: None,
            output_file: None,
            output_unavailable: false,
        },
    )
}

pub(super) struct ReadBody {
    pub operation: String,
    pub text: String,
    pub served: ServedFile,
    pub omission: Option<Omission>,
    pub output_file: Option<OutputFileReference>,
    pub output_unavailable: bool,
}

pub(super) fn body(call: &ToolCall, spec: ReadBody) -> ToolResult {
    let ReadBody {
        operation,
        text,
        served,
        omission,
        output_file,
        output_unavailable,
    } = spec;
    base(
        call,
        ReadResultBase {
            operation,
            execution_outcome: ExecutionOutcome::Completed,
            bounded_output: (!text.is_empty()).then_some(text),
            omission,
            served: Some(served),
            image: None,
            output_file,
            output_unavailable,
        },
    )
}

pub(super) fn image(
    call: &ToolCall,
    operation: String,
    message: String,
    record: ImageRecord,
    output_file: Option<OutputFileReference>,
    output_unavailable: bool,
) -> ToolResult {
    base(
        call,
        ReadResultBase {
            operation,
            execution_outcome: ExecutionOutcome::Completed,
            bounded_output: Some(message),
            omission: None,
            served: None,
            image: Some(record),
            output_file,
            output_unavailable,
        },
    )
}

struct ReadResultBase {
    operation: String,
    execution_outcome: ExecutionOutcome,
    bounded_output: Option<String>,
    omission: Option<Omission>,
    served: Option<ServedFile>,
    image: Option<ImageRecord>,
    output_file: Option<OutputFileReference>,
    output_unavailable: bool,
}

fn base(call: &ToolCall, spec: ReadResultBase) -> ToolResult {
    ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: call.call_id.clone(),
        tool_name: call.tool_name.clone(),
        operation: spec.operation,
        execution_outcome: spec.execution_outcome,
        effect_outcome: EffectOutcome::None,
        termination: None,
        exit_code: None,
        bounded_output: spec.bounded_output,
        omission: spec.omission,
        output_file: spec.output_file,
        output_unavailable: spec.output_unavailable,
        served: spec.served,
        files: None,
        edit_mode: None,
        image: spec.image,
        task: None,
        child: None,
    }
}
