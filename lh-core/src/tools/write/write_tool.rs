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

pub(crate) struct WriteTool {
    workspace_root: PathBuf,
    session_id: String,
    full_reads: FullReads,
    write_locks: PathWriteLocks,
    snapshots: EditSnapshots,
    file_access: Arc<dyn FileAccess>,
}

impl WriteTool {
    pub(crate) fn new(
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
        let Ok(resolved) =
            crate::tools::approval::resolve_path(&self.workspace_root, &arguments.path)
        else {
            return file_write_rejected(
                call,
                arguments.path.clone(),
                t!(PATH_FAILED, path = arguments.path.as_str()).to_string(),
            );
        };
        let display = resolved.strip_prefix(&self.workspace_root).map_or_else(
            |_| resolved.display().to_string(),
            |relative| relative.display().to_string(),
        );
        if let Some(result) = self
            .authorize_write(call, context, &resolved, &display)
            .await
        {
            return result;
        }
        if let Some(result) = self.check_target_stat(call, &resolved, &display).await {
            return result;
        }
        let (existing, original_text) = match self
            .load_validated_existing(call, &resolved, &display)
            .await
        {
            Ok(loaded) => loaded,
            Err(result) => return *result,
        };
        let target = WriteTarget {
            resolved: &resolved,
            display: &display,
            content: &arguments.content,
        };
        let new_revision = match self.write_locked(call, &target, existing.as_deref()).await {
            Ok(revision) => revision,
            Err(result) => return *result,
        };
        self.record_and_finish(call, context, &target, &original_text, new_revision)
            .await
    }

    async fn authorize_write(
        &self,
        call: &ToolCall,
        context: &ToolCallContext<'_>,
        resolved: &Path,
        display: &str,
    ) -> Option<ToolResult> {
        let action = Action::PathWrite(PathWriteAction {
            path: resolved.to_path_buf(),
            location: self.file_access.location(),
        });
        let decision = tokio::select! {
            biased;
            _ = context.cancel.cancelled() => {
                return Some(crate::tools::interrupted_tool_result(call, self.file_access.location()));
            }
            decision = context.approval.authorize(&action, context.call_entry, context.now, &context.cancel) => decision,
        };
        match decision {
            Decision::Denied { reason } => {
                Some(file_write_rejected(call, display.to_owned(), reason))
            }
            Decision::Allowed { .. } => None,
        }
    }

    async fn check_target_stat(
        &self,
        call: &ToolCall,
        resolved: &Path,
        display: &str,
    ) -> Option<ToolResult> {
        match self.file_access.stat(resolved).await {
            Ok(FileStat::Directory) => Some(file_write_rejected(
                call,
                display.to_owned(),
                t!(IS_DIRECTORY, path = display).to_string(),
            )),
            Ok(FileStat::SpecialFile { kind }) => Some(file_write_rejected(
                call,
                display.to_owned(),
                t!(SPECIAL_FILE, path = display, kind = kind.as_str()).to_string(),
            )),
            _ => None,
        }
    }

    async fn load_validated_existing(
        &self,
        call: &ToolCall,
        resolved: &Path,
        display: &str,
    ) -> Result<(Option<Vec<u8>>, String), Box<ToolResult>> {
        let existing = self
            .load(resolved)
            .await
            .map_err(|message| Box::new(file_write_failed(call, display.to_owned(), message)))?;
        let Some(bytes) = &existing else {
            return Ok((None, String::new()));
        };
        let original_text = match files::sniff(bytes) {
            files::FileKind::Text => {
                files::normalize(bytes).map_or_default(|original| original.text)
            }
            _ => {
                return Err(Box::new(file_write_rejected(
                    call,
                    display.to_owned(),
                    t!(BINARY_TARGET, path = display).to_string(),
                )));
            }
        };
        let revision = files::revision(bytes);
        if self.full_reads.revision(resolved) != Some(revision) {
            return Err(Box::new(file_write_rejected(
                call,
                display.to_owned(),
                t!(WHOLE_FILE_UNREAD, path = display).to_string(),
            )));
        }
        Ok((existing, original_text))
    }

    async fn write_locked(
        &self,
        call: &ToolCall,
        target: &WriteTarget<'_>,
        existing: Option<&[u8]>,
    ) -> Result<String, Box<ToolResult>> {
        let _guard = self.write_locks.lock(target.resolved).await;
        let current = self.load(target.resolved).await.map_err(|message| {
            Box::new(file_write_failed(call, target.display.to_owned(), message))
        })?;
        let stale = match (existing, current.as_deref()) {
            (Some(before), Some(now)) => files::revision(before) != files::revision(now),
            (None, None) => false,
            _ => true,
        };
        if stale {
            return Err(Box::new(file_write_rejected(
                call,
                target.display.to_owned(),
                t!(WRITE_STALE, path = target.display).to_string(),
            )));
        }
        if let Err(error) = self
            .file_access
            .write_atomic(target.resolved, target.content.as_bytes())
            .await
        {
            return Err(Box::new(file_write_failed(
                call,
                target.display.to_owned(),
                t!(WRITE_FAILED, path = target.display, detail = error.as_str()).to_string(),
            )));
        }
        Ok(files::revision(target.content.as_bytes()))
    }

    async fn record_and_finish(
        &self,
        call: &ToolCall,
        context: &ToolCallContext<'_>,
        target: &WriteTarget<'_>,
        original_text: &str,
        new_revision: String,
    ) -> ToolResult {
        self.full_reads.record(target.resolved, &new_revision);
        let normalized = files::normalize(target.content.as_bytes())
            .map_or_else(|| target.content.to_owned(), |file| file.text);
        self.snapshots
            .record_write(target.resolved, &normalized, None);
        let diff = files::unified_diff(target.display, original_text, target.content);
        let bounded = bound_head(&diff, &DEFAULT_OUTPUT_LIMITS);
        let (output_file, output_unavailable) = if bounded.omission.is_some() {
            self.spool_diff(context, &diff).await
        } else {
            (None, false)
        };
        file_write_committed(
            call,
            CommittedEditResult {
                operation: target.display.to_owned(),
                mode: "write",
                files: vec![FileWrite {
                    path: target.display.to_owned(),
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

    async fn spool_diff(
        &self,
        context: &ToolCallContext<'_>,
        diff: &str,
    ) -> (Option<crate::tools::results::OutputFileReference>, bool) {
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
                Ok(reference) => (Some(reference), false),
                Err(_) => (None, true),
            },
            Err(_) => (None, true),
        }
    }
}

struct WriteTarget<'a> {
    resolved: &'a Path,
    display: &'a str,
    content: &'a str,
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
