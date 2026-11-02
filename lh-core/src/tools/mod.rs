mod strings;
mod tool_result;
mod tool_result_payload;
mod tool_result_rendering;

pub use tool_result::{
    EffectOutcome, ExecutionOutcome, Omission, OutputFileReference, ReachedLimit, ToolResult,
};
pub use tool_result_payload::{payload_tool_result, tool_result_payload};
pub use tool_result_rendering::render_tool_result;
