use std::{
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

use super::{
    output_bounds::{DEFAULT_OUTPUT_LIMITS, bound_head},
    output_files::{OutputFileId, OutputRecorder},
    output_spool::{SaveSpoolSpec, save_spool_with_cap},
    tool_result::{OutputFileReference, ToolResult},
};
use crate::{
    entry_tree::EntryOrdinal,
    project_state::{session_output_file, session_output_recorded_path},
    store::{SpoolCap, TimestampMs},
    tools::ToolCallContext,
};

static NEXT_OUTPUT_FILE: AtomicU64 = AtomicU64::new(1);

pub(crate) struct ExternalOutput<'a> {
    pub text: String,
    pub file_prefix: &'static str,
    pub workspace_root: &'a Path,
    pub session_id: &'a str,
}

impl ExternalOutput<'_> {
    pub(crate) async fn attach_to(
        self,
        result: ToolResult,
        context: &ToolCallContext<'_>,
    ) -> ToolResult {
        let bounded = bound_head(&self.text, &DEFAULT_OUTPUT_LIMITS);
        if bounded.omission.is_none() {
            return result.with_output(self.text);
        }
        let output_file = self
            .save(context.call_entry, context.output, context.now)
            .await;
        ToolResult {
            omission: bounded.omission,
            output_unavailable: output_file.is_none(),
            output_file,
            ..result.with_output(bounded.text.unwrap_or_default())
        }
    }

    pub(crate) async fn save(
        &self,
        call_entry: EntryOrdinal,
        recorder: &OutputRecorder,
        now: TimestampMs,
    ) -> Option<OutputFileReference> {
        let number = NEXT_OUTPUT_FILE.fetch_add(1, Ordering::Relaxed);
        let file_stem = format!("{}-{}-{number}", self.file_prefix, call_entry.0);
        let file_name = format!("{file_stem}.out");
        let output_file_id = OutputFileId::new(file_stem).ok()?;
        save_spool_with_cap(SaveSpoolSpec {
            spool_path: &session_output_file(self.workspace_root, self.session_id, &file_name),
            bytes: self.text.as_bytes(),
            cap: SpoolCap::external_default(),
            recorder,
            output_file_id: &output_file_id,
            recorded_path: &session_output_recorded_path(self.session_id, &file_name),
            created_at: now,
        })
        .await
        .ok()
    }
}
