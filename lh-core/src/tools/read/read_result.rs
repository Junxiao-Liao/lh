use crate::tools::ExecutionLocation;

use crate::{
    provider::ToolCall,
    tools::results::{
        EffectOutcome, ExecutionOutcome, ImageRecord, Omission, OutputFileReference, ServedFile,
        ToolResult,
    },
};

pub fn rejected(call: &ToolCall, operation: String, message: String) -> ToolResult {
    base(
        call,
        operation,
        ExecutionOutcome::Rejected,
        Some(message),
        None,
        None,
        None,
        None,
        false,
    )
}

pub fn failed(call: &ToolCall, operation: String, message: String) -> ToolResult {
    base(
        call,
        operation,
        ExecutionOutcome::Failed,
        Some(message),
        None,
        None,
        None,
        None,
        false,
    )
}

pub fn record(call: &ToolCall, operation: String, message: String) -> ToolResult {
    base(
        call,
        operation,
        ExecutionOutcome::Completed,
        Some(message),
        None,
        None,
        None,
        None,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn body(
    call: &ToolCall,
    operation: String,
    text: String,
    served: ServedFile,
    omission: Option<Omission>,
    output_file: Option<OutputFileReference>,
    output_unavailable: bool,
) -> ToolResult {
    base(
        call,
        operation,
        ExecutionOutcome::Completed,
        (!text.is_empty()).then_some(text),
        omission,
        Some(served),
        None,
        output_file,
        output_unavailable,
    )
}

pub fn image(
    call: &ToolCall,
    operation: String,
    message: String,
    record: ImageRecord,
    output_file: Option<OutputFileReference>,
    output_unavailable: bool,
) -> ToolResult {
    base(
        call,
        operation,
        ExecutionOutcome::Completed,
        Some(message),
        None,
        None,
        Some(record),
        output_file,
        output_unavailable,
    )
}

#[allow(clippy::too_many_arguments)]
fn base(
    call: &ToolCall,
    operation: String,
    execution_outcome: ExecutionOutcome,
    bounded_output: Option<String>,
    omission: Option<Omission>,
    served: Option<ServedFile>,
    image: Option<ImageRecord>,
    output_file: Option<OutputFileReference>,
    output_unavailable: bool,
) -> ToolResult {
    ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: call.call_id.clone(),
        tool_name: call.tool_name.clone(),
        operation,
        execution_outcome,
        effect_outcome: EffectOutcome::None,
        termination: None,
        exit_code: None,
        bounded_output,
        omission,
        output_file,
        output_unavailable,
        served,
        files: None,
        edit_mode: None,
        image,
        task: None,
        child: None,
    }
}
