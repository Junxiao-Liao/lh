mod child_report;
mod error;
mod external_output;
mod file_results;
mod output_bounds;
mod output_files;
mod output_spool;
mod output_tail;
mod strings;
mod task_report;
mod termination;
mod tool_call_payload;
mod tool_images;
mod tool_result;
mod tool_result_payload;
mod tool_result_rendering;
mod tool_result_status;

pub use error::OutputFileError;

pub use child_report::ChildReport;
pub(crate) use external_output::ExternalOutput;
pub(crate) use file_results::{FileWrite, ImageRecord, ServedFile, StoredImage};
pub(crate) use output_bounds::OutputLimits;
pub(crate) use output_bounds::{
    BoundedOutput, DEFAULT_OUTPUT_LIMITS, bound_head, bound_output, json_text,
};
pub(crate) use output_files::OutputFiles;
pub(crate) use output_files::{ByteCount, OutputFile, OutputFileId, OutputRecorder};
pub(crate) use output_spool::OutputSpool;
pub(crate) use output_spool::save_spool;
pub(crate) use output_tail::OutputTail;
pub use task_report::TaskReport;
pub use termination::Termination;
pub(crate) use tool_call_payload::{payload_tool_call, tool_call_payload};
pub(crate) use tool_images::{stored_path, tool_images};
pub use tool_result::{
    EffectOutcome, ExecutionOutcome, Omission, OutputFileReference, ReachedLimit, ToolResult,
};
pub(crate) use tool_result_payload::{payload_tool_result, tool_result_payload};
pub(crate) use tool_result_rendering::render_tool_result;

pub(crate) use output_files::register;
