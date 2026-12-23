use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use rust_i18n::t;

use crate::{
    project_state::{session_output_file, session_output_recorded_path},
    provider::ToolCall,
    tools::{
        Action, Decision, ExecutionLocation, PathWriteAction, Tool, ToolCallContext,
        edit::{
            CommittedEditResult, committed as file_write_committed, failed as file_write_failed,
            hashline::EditSnapshots, rejected as file_write_rejected,
        },
        files::{self, FileAccess, FileStat, FullReads, PathWriteLocks, ReadFailure},
        results::{DEFAULT_OUTPUT_LIMITS, FileWrite, OutputFileId, ToolResult, bound_head},
        strings::{
            BINARY_TARGET, IS_DIRECTORY, PATH_FAILED, SPECIAL_FILE, WHOLE_FILE_UNREAD, WRITE_FAILED,
        },
        write::{strings::WRITE_STALE, write_arguments},
    },
};

pub struct WriteTool {
    workspace_root: PathBuf,
    session_id: String,
    full_reads: FullReads,
    write_locks: PathWriteLocks,
    snapshots: EditSnapshots,
    file_access: Arc<dyn FileAccess>,
}

impl WriteTool {
    pub fn new(
        workspace_root: &Path,
        session_id: &str,
        full_reads: FullReads,
        write_locks: PathWriteLocks,
        snapshots: EditSnapshots,
        file_access: Arc<dyn FileAccess>,
    ) -> Self {
        Self {
            workspace_root: workspace_root.to_path_buf(),
            session_id: session_id.to_owned(),
            full_reads,
            write_locks,
            snapshots,
            file_access,
        }
    }
}

#[async_trait::async_trait]
impl Tool for WriteTool {
    fn name(&self) -> &str {
        "write"
    }

    fn description(&self) -> &str {
        crate::prompts::write_tool_definition().description()
    }

    fn input_schema(&self) -> serde_json::Value {
        let definition = crate::prompts::write_tool_definition();
        serde_json::json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": definition.param("path") },
                "content": { "type": "string", "description": definition.param("content") }
            },
            "required": ["path", "content"],
            "additionalProperties": false
        })
    }

    fn execution_location(&self) -> ExecutionLocation {
        self.file_access.location()
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let mut result = self.execute_inner(call, context).await;
        result.execution_location = self.file_access.location();
        result
    }
}

impl WriteTool {
    async fn execute_inner(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let arguments = match write_arguments::parse_arguments(&call.arguments) {
            Ok(arguments) => arguments,
            Err(error) => {
                return file_write_rejected(call, call.arguments.clone(), error.message());
            }
        };
        let resolved =
            match crate::tools::approval::resolve_path(&self.workspace_root, &arguments.path) {
                Ok(resolved) => resolved,
                Err(_) => {
                    return file_write_rejected(
                        call,
                        arguments.path.clone(),
                        t!(PATH_FAILED, path = arguments.path.as_str()).to_string(),
                    );
                }
            };
        let display = resolved
            .strip_prefix(&self.workspace_root)
            .map(|relative| relative.display().to_string())
            .unwrap_or_else(|_| resolved.display().to_string());
        let action = Action::PathWrite(PathWriteAction {
            path: resolved.clone(),
            location: self.file_access.location(),
        });
        let decision = tokio::select! {
            biased;
            _ = context.cancel.cancelled() => {
                return crate::tools::interrupted_tool_result(call, self.file_access.location());
            }
            decision = context.approval.authorize(&action, context.call_entry, context.now, &context.cancel) => decision,
        };
        if let Decision::Denied { reason } = decision {
            return file_write_rejected(call, display, reason);
        }
        match self.file_access.stat(&resolved).await {
            Ok(FileStat::Directory) => {
                return file_write_rejected(
                    call,
                    display.clone(),
                    t!(IS_DIRECTORY, path = display.as_str()).to_string(),
                );
            }
            Ok(FileStat::SpecialFile { kind }) => {
                return file_write_rejected(
                    call,
                    display.clone(),
                    t!(SPECIAL_FILE, path = display.as_str(), kind = kind.as_str()).to_string(),
                );
            }
            _ => {}
        }
        let existing = match self.load(&resolved).await {
            Ok(existing) => existing,
            Err(message) => return file_write_failed(call, display, message),
        };
        let original_text = match &existing {
            Some(bytes) => match files::sniff(bytes) {
                files::FileKind::Text => files::normalize(bytes)
                    .map(|original| original.text)
                    .unwrap_or_default(),
                _ => {
                    return file_write_rejected(
                        call,
                        display.clone(),
                        t!(BINARY_TARGET, path = display.as_str()).to_string(),
                    );
                }
            },
            None => String::new(),
        };
        if let Some(bytes) = &existing {
            let revision = files::revision(bytes);
            if self.full_reads.revision(&resolved) != Some(revision) {
                return file_write_rejected(
                    call,
                    display.clone(),
                    t!(WHOLE_FILE_UNREAD, path = display.as_str()).to_string(),
                );
            }
        }
        let _guard = self.write_locks.lock(&resolved).await;
        let current = match self.load(&resolved).await {
            Ok(current) => current,
            Err(message) => return file_write_failed(call, display, message),
        };
        let stale = match (&existing, &current) {
            (Some(before), Some(now)) => files::revision(before) != files::revision(now),
            (None, None) => false,
            _ => true,
        };
        if stale {
            return file_write_rejected(
                call,
                display.clone(),
                t!(WRITE_STALE, path = display.as_str()).to_string(),
            );
        }
        if let Err(error) = self
            .file_access
            .write_atomic(&resolved, arguments.content.as_bytes())
            .await
        {
            return file_write_failed(
                call,
                display.clone(),
                t!(
                    WRITE_FAILED,
                    path = display.as_str(),
                    detail = error.as_str()
                )
                .to_string(),
            );
        }
        let new_revision = files::revision(arguments.content.as_bytes());
        self.full_reads.record(&resolved, &new_revision);
        let normalized = files::normalize(arguments.content.as_bytes())
            .map(|file| file.text)
            .unwrap_or_else(|| arguments.content.clone());
        self.snapshots.record_write(&resolved, &normalized, None);
        let diff = files::unified_diff(&display, &original_text, &arguments.content);
        let bounded = bound_head(&diff, &DEFAULT_OUTPUT_LIMITS);
        let mut output_file = None;
        let mut output_unavailable = false;
        if bounded.omission.is_some() {
            let file_stem = format!("write-{}", context.call_entry.0);
            let file_name = format!("{file_stem}.diff");
            let spool_path = session_output_file(&self.workspace_root, &self.session_id, &file_name);
            let recorded = session_output_recorded_path(&self.session_id, &file_name);
            match OutputFileId::new(&file_stem) {
                Ok(id) => match crate::tools::results::save_spool(
                    &spool_path,
                    diff.as_bytes(),
                    context.output,
                    &id,
                    &recorded,
                    context.now,
                )
                .await
                {
                    Ok(reference) => output_file = Some(reference),
                    Err(_) => output_unavailable = true,
                },
                Err(_) => output_unavailable = true,
            }
        }
        file_write_committed(
            call,
            CommittedEditResult {
                operation: display.clone(),
                mode: "write",
                files: vec![FileWrite {
                    path: display,
                    revision: new_revision,
                    committed: true,
                }],
                diff: bounded.text,
                omission: bounded.omission,
                output_file,
                output_unavailable,
            },
        )
    }
}

impl WriteTool {
    async fn load(&self, resolved: &Path) -> Result<Option<Vec<u8>>, String> {
        match self.file_access.read_bytes(resolved).await {
            Ok(bytes) => Ok(Some(bytes)),
            Err(ReadFailure::Io(source)) if source.kind() == std::io::ErrorKind::NotFound => {
                Ok(None)
            }
            Err(failure) => Err(failure.message()),
        }
    }
}
