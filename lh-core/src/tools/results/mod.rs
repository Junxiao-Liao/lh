mod error;
mod file_results;
mod output_bounds;
mod output_files;
mod output_spool;
mod output_tail;
mod strings;
mod child_report;
mod task_report;
mod termination;
mod tool_call_payload;
mod tool_result;
mod tool_result_payload;
mod tool_result_rendering;
mod tool_result_status;

pub use error::OutputFileError;
pub use crate::tools::approval::ExecutionLocation;
pub use file_results::{FileWrite, ImageRecord, ServedFile};
pub use output_bounds::{
    BoundedOutput, DEFAULT_OUTPUT_LIMITS, OutputLimits, bound_head, bound_output,
};
pub use output_files::{ByteCount, OutputFile, OutputFileId, OutputFiles, OutputRecorder};
pub use output_spool::{OutputSpool, save_spool};
pub use output_tail::OutputTail;
pub use child_report::ChildReport;
pub use task_report::TaskReport;
pub use termination::Termination;
pub use tool_call_payload::{payload_tool_call, tool_call_payload};
pub use tool_result::{
    EffectOutcome, ExecutionOutcome, Omission, OutputFileReference, ReachedLimit, ToolResult,
};
pub use tool_result_payload::{payload_tool_result, tool_result_payload};
pub use tool_result_rendering::render_tool_result;

pub(crate) use output_files::register;
