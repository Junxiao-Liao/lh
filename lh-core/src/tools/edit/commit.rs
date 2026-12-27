use rust_i18n::t;

use crate::{
    project_state::{session_output_file, session_output_recorded_path},
    provider::ToolCall,
    tools::{
        ToolCallContext,
        edit::{
            edit_result,
            edit_tool::EditTool,
            mode::EditMode,
            prepare::{Payload, Prepared},
            strings::{EDIT_STALE, EDIT_STALE_DELETED},
        },
        files::{self, LineCoverage},
        results::{
            DEFAULT_OUTPUT_LIMITS, FileWrite, OutputFileId, ToolResult, bound_head, save_spool,
        },
        strings::WRITE_FAILED,
    },
};

impl EditTool {
    pub(super) async fn commit(
        &self,
        call: &ToolCall,
        operation: String,
        mode: EditMode,
        prepared: Vec<Prepared>,
        context: &ToolCallContext<'_>,
    ) -> ToolResult {
        let mut writes = Vec::new();
        let mut diff = String::new();
        let mut notices = String::new();
        for file in prepared {
            let write = self.commit_file(&file, mode, &mut diff, &mut notices).await;
            writes.push(write);
        }
        let bounded_output = bound_head(&diff, &DEFAULT_OUTPUT_LIMITS);
        let omission = bounded_output.omission;
        let (output_file, output_unavailable) = if omission.is_some() {
            self.spool_diff(context, &diff).await
        } else {
            (None, false)
        };
        let bounded = match (notices.is_empty(), bounded_output.text) {
            (true, text) => text,
            (false, Some(text)) => Some(format!("{notices}{text}")),
            (false, None) => Some(notices),
        };
        edit_result::committed(
            call,
            edit_result::CommittedEditResult {
                operation,
                mode: mode.as_str(),
                files: writes,
                diff: bounded,
                omission,
                output_file,
                output_unavailable,
            },
        )
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "no other tool call may write the file between the check and the write"
    )]
    async fn commit_file(
        &self,
        file: &Prepared,
        mode: EditMode,
        diff: &mut String,
        notices: &mut String,
    ) -> FileWrite {
        let _guard = self.write_locks.lock(&file.target.resolved).await;
        let current = self.read_existing(&file.target.resolved).await;
        let current_revision = match &current {
            Ok(Some(bytes)) => Some(files::revision(bytes)),
            _ => None,
        };
        let stale = match (&file.target.payload, &current_revision) {
            (Payload::Patch(patch), None) if patch.create => false,
            (_, Some(revision)) => *revision != file.revision,
            (_, None) => true,
        };
        if stale {
            record_stale_notice(notices, file, current_revision.as_deref());
            return FileWrite {
                path: file.target.display.clone(),
                revision: file.revision.clone(),
                committed: false,
            };
        }
        let encoded = (!file.delete).then(|| files::encode(&file.original, &file.new_text));
        let outcome = match &encoded {
            Some(bytes) => {
                self.file_access
                    .write_atomic(&file.target.resolved, bytes)
                    .await
            }
            None => self.file_access.remove(&file.target.resolved).await,
        };
        let committed = outcome.is_ok();
        if let Err(detail) = outcome {
            notices.push_str(&t!(
                WRITE_FAILED,
                path = file.target.display.as_str(),
                detail = detail.as_str()
            ));
            notices.push('\n');
        }
        let new_revision = match (&encoded, committed) {
            (Some(bytes), true) => files::revision(bytes),
            _ => file.revision.clone(),
        };
        if committed {
            self.after_write(file, mode, &new_revision);
            diff.push_str(&file.diff());
        }
        FileWrite {
            path: file.target.display.clone(),
            revision: new_revision,
            committed,
        }
    }

    async fn spool_diff(
        &self,
        context: &ToolCallContext<'_>,
        diff: &str,
    ) -> (Option<crate::tools::results::OutputFileReference>, bool) {
        let file_stem = format!("edit-{}", context.call_entry.0);
        let file_name = format!("{file_stem}.diff");
        let spool_path = session_output_file(&self.workspace_root, &self.session_id, &file_name);
        let recorded = session_output_recorded_path(&self.session_id, &file_name);
        match OutputFileId::new(&file_stem) {
            Ok(id) => match save_spool(
                &spool_path,
                diff.as_bytes(),
                context.output,
                &id,
                &recorded,
                context.now,
            )
            .await
            {
                Ok(reference) => (Some(reference), false),
                Err(_) => (None, true),
            },
            Err(_) => (None, true),
        }
    }

    fn after_write(&self, file: &Prepared, mode: EditMode, new_revision: &str) {
        self.read_coverage.forget(&file.target.resolved);
        if mode == EditMode::Hashline {
            let carried = self
                .snapshots
                .head(&file.target.resolved)
                .and_then(|snapshot| snapshot.seen)
                .map(|seen| {
                    let mut carried = LineCoverage::default();
                    for run in files::line_runs(&file.original.text, &file.new_text) {
                        for offset in 0..run.len {
                            let old_line = (run.old_start + offset) as u64 + 1;
                            if seen.contains(old_line) {
                                let new_line = (run.new_start + offset) as u64 + 1;
                                carried.add(new_line, new_line);
                            }
                        }
                    }
                    carried
                });
            self.snapshots
                .record_write(&file.target.resolved, new_revision, carried);
        } else {
            self.snapshots.invalidate(&file.target.resolved);
        }
    }
}

fn record_stale_notice(notices: &mut String, file: &Prepared, current_revision: Option<&str>) {
    match current_revision {
        Some(actual) => {
            notices.push_str(&t!(
                EDIT_STALE,
                path = file.target.display.as_str(),
                expected = file.revision.as_str(),
                actual = actual
            ));
        }
        None => {
            notices.push_str(&t!(
                EDIT_STALE_DELETED,
                path = file.target.display.as_str(),
                expected = file.revision.as_str()
            ));
        }
    }
    notices.push('\n');
}
