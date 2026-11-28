use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use rust_i18n::t;

use crate::{
    configuration::{ConfigurationKey, SharedConfiguration},
    project_state::{session_output_directory, session_output_recorded_path},
    provider::{Provider, ThinkingValue, ToolCall, keys::ThinkingKey},
    session_debug_log::{CacheOutcome, DebugEventKind, SessionDebugLog},
    store::TimestampMs,
    tools::{
        Action, Decision, ExecutionLocation, PathWriteAction, Tool, ToolCallContext,
        edit::{
            edit_arguments::{self, EditArguments},
            exact::{self, Replacement},
            hashline::{self, EditSnapshots},
            lazy, lazy_prompt,
            mode::{EditMode, EditModeKey},
            patch::{self, FilePatch},
            search_replace,
        },
        files::{self, FileAccess, FileText, FullReads, PathWriteLocks, ReadFailure},
        results::{DEFAULT_OUTPUT_LIMITS, FileWrite, OutputFileId, ToolResult, bound_head},
        strings::{BINARY_TARGET, WRITE_FAILED},
    },
};

use super::{
    edit_result,
    strings::{EDIT_APPLY_EMPTY, EDIT_APPLY_FAILED, EDIT_MISSING_FILE, EDIT_STALE, HASHLINE_PARSE},
};

pub struct EditTool {
    workspace_root: PathBuf,
    session_id: String,
    configuration: SharedConfiguration,
    full_reads: FullReads,
    write_locks: PathWriteLocks,
    snapshots: EditSnapshots,
    apply_provider: Arc<dyn Provider>,
    apply_model: String,
    thinking: f64,
    file_access: Arc<dyn FileAccess>,
    debug_log: Arc<SessionDebugLog>,
}

impl EditTool {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        workspace_root: &Path,
        session_id: &str,
        configuration: SharedConfiguration,
        full_reads: FullReads,
        write_locks: PathWriteLocks,
        snapshots: EditSnapshots,
        apply_provider: Arc<dyn Provider>,
        apply_model: String,
        file_access: Arc<dyn FileAccess>,
    ) -> Self {
        Self {
            workspace_root: workspace_root.to_path_buf(),
            session_id: session_id.to_owned(),
            configuration,
            full_reads,
            write_locks,
            snapshots,
            apply_provider,
            apply_model,
            thinking: 0.0,
            file_access,
            debug_log: SessionDebugLog::noop(),
        }
    }

    pub fn with_thinking(mut self, thinking: f64) -> Self {
        self.thinking = thinking;
        self
    }

    pub fn with_debug_log(mut self, debug_log: Arc<SessionDebugLog>) -> Self {
        self.debug_log = debug_log;
        self
    }
}

enum Payload {
    Exact(Vec<Replacement>),
    Blocks(String),
    Skeleton(String),
    Patch(FilePatch),
    Hashline(hashline::Section),
}

struct Target {
    display: String,
    resolved: PathBuf,
    payload: Payload,
}

struct Prepared {
    target: Target,
    original: FileText,
    revision: String,
    new_text: String,
    delete: bool,
}

#[async_trait::async_trait]
impl Tool for EditTool {
    fn name(&self) -> &str {
        "edit"
    }

    fn description(&self) -> &str {
        match EditModeKey::resolve(&self.configuration.get()) {
            EditMode::Exact => {
                "Edit files by exact replacement: files[].edits[] with old_text and new_text. \
                 old_text must match the current content exactly once, including whitespace; \
                 add context to disambiguate. Read a file before editing it."
            }
            EditMode::Hashline => {
                "Edit files by hashline patch: input is *** Begin Patch / [path#TAG] sections / \
                 *** End Patch with PUT N.=M: (replace), PUT <N: / PUT >N: / PUT >$: (insert), \
                 CUT N.=M (delete) and + payload lines. The TAG and line numbers come from the \
                 read output; only displayed lines can be anchored."
            }
            EditMode::SearchReplace => {
                "Edit files with SEARCH/REPLACE blocks: files[].blocks contains <<<<<<< SEARCH / \
                 ======= / >>>>>>> REPLACE sections whose SEARCH content matches the current \
                 file exactly once."
            }
            EditMode::Patch => {
                "Edit files with a unified diff: diff contains ---/+++ file headers and @@ hunks \
                 with context, - and + lines. Context is sought fuzzily, so line numbers may be \
                 approximate, but ambiguous context is refused."
            }
            EditMode::Lazy => {
                "Edit files by lazy skeleton: files[].skeleton is the new file with unchanged \
                 regions elided as '... existing code ...' lines; a fast apply model merges it \
                 into the whole file. Read the whole file first."
            }
        }
    }

    fn input_schema(&self) -> serde_json::Value {
        match EditModeKey::resolve(&self.configuration.get()) {
            EditMode::Exact => serde_json::json!({
                "type": "object",
                "properties": {
                    "files": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "path": { "type": "string" },
                                "edits": {
                                    "type": "array",
                                    "items": {
                                        "type": "object",
                                        "properties": {
                                            "old_text": { "type": "string" },
                                            "new_text": { "type": "string" }
                                        },
                                        "required": ["old_text", "new_text"],
                                        "additionalProperties": false
                                    }
                                }
                            },
                            "required": ["path", "edits"],
                            "additionalProperties": false
                        }
                    }
                },
                "required": ["files"],
                "additionalProperties": false
            }),
            EditMode::Hashline => serde_json::json!({
                "type": "object",
                "properties": { "input": { "type": "string" } },
                "required": ["input"],
                "additionalProperties": false
            }),
            EditMode::SearchReplace => serde_json::json!({
                "type": "object",
                "properties": {
                    "files": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "path": { "type": "string" },
                                "blocks": { "type": "string" }
                            },
                            "required": ["path", "blocks"],
                            "additionalProperties": false
                        }
                    }
                },
                "required": ["files"],
                "additionalProperties": false
            }),
            EditMode::Patch => serde_json::json!({
                "type": "object",
                "properties": { "diff": { "type": "string" } },
                "required": ["diff"],
                "additionalProperties": false
            }),
            EditMode::Lazy => serde_json::json!({
                "type": "object",
                "properties": {
                    "files": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "path": { "type": "string" },
                                "skeleton": { "type": "string" }
                            },
                            "required": ["path", "skeleton"],
                            "additionalProperties": false
                        }
                    }
                },
                "required": ["files"],
                "additionalProperties": false
            }),
        }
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

impl EditTool {
    async fn execute_inner(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let mode = EditModeKey::resolve(&self.configuration.get());
        let arguments = match edit_arguments::parse_arguments(mode, &call.arguments) {
            Ok(arguments) => arguments,
            Err(error) => {
                return edit_result::rejected(call, call.arguments.clone(), error.message());
            }
        };
        let targets = match self.targets(arguments) {
            Ok(targets) => targets,
            Err(message) => return edit_result::rejected(call, mode.as_str().to_owned(), message),
        };
        let operation = targets
            .iter()
            .map(|target| target.display.clone())
            .collect::<Vec<_>>()
            .join(", ");
        for target in &targets {
            let action = Action::PathWrite(PathWriteAction {
                path: target.resolved.clone(),
                location: self.file_access.location(),
            });
            if let Decision::Denied { reason } = context
                .approval
                .authorize(&action, context.call_entry, context.now)
                .await
            {
                return edit_result::rejected(call, operation, reason);
            }
        }
        let mut prepared = Vec::new();
        for target in targets {
            match self.prepare(call, target, context.now).await {
                Ok(file) => prepared.push(file),
                Err(result) => return *result,
            }
        }
        self.commit(call, operation, mode, prepared, context).await
    }
}

impl EditTool {
    fn targets(&self, arguments: EditArguments) -> Result<Vec<Target>, String> {
        let mut targets = Vec::new();
        match arguments {
            EditArguments::Exact(files) => {
                for file in files {
                    targets.push(self.target(&file.path, Payload::Exact(file.edits))?);
                }
            }
            EditArguments::SearchReplace(files) => {
                for file in files {
                    targets.push(self.target(&file.path, Payload::Blocks(file.blocks))?);
                }
            }
            EditArguments::Lazy(files) => {
                for file in files {
                    targets.push(self.target(&file.path, Payload::Skeleton(file.skeleton))?);
                }
            }
            EditArguments::Patch(diff) => {
                let files = patch::parse(&diff).map_err(|error| error.message("diff"))?;
                for file in files {
                    targets.push(self.target(&file.path.clone(), Payload::Patch(file))?);
                }
            }
            EditArguments::Hashline(input) => {
                let patch = hashline::parse(&input).map_err(|error| {
                    t!(
                        HASHLINE_PARSE,
                        line = error.line,
                        detail = error.detail.as_str()
                    )
                    .to_string()
                })?;
                for section in patch.sections {
                    targets.push(self.target(&section.path.clone(), Payload::Hashline(section))?);
                }
            }
        }
        Ok(targets)
    }

    fn target(&self, raw: &str, payload: Payload) -> Result<Target, String> {
        let resolved = crate::tools::approval::resolve_path(&self.workspace_root, raw)
            .map_err(|_| t!(super::super::strings::PATH_FAILED, path = raw).to_string())?;
        Ok(Target {
            display: self.display(&resolved),
            resolved,
            payload,
        })
    }

    fn display(&self, resolved: &Path) -> String {
        resolved
            .strip_prefix(&self.workspace_root)
            .map(|relative| relative.display().to_string())
            .unwrap_or_else(|_| resolved.display().to_string())
    }

    async fn prepare(
        &self,
        call: &ToolCall,
        target: Target,
        now: TimestampMs,
    ) -> Result<Prepared, Box<ToolResult>> {
        let bytes = match self.read_existing(&target.resolved).await {
            Ok(bytes) => bytes,
            Err(message) => {
                return Err(Box::new(edit_result::failed(
                    call,
                    target.display.clone(),
                    message,
                )));
            }
        };
        let creating = matches!(&target.payload, Payload::Patch(file) if file.create);
        let bytes = match bytes {
            Some(bytes) => bytes,
            None => {
                if creating {
                    Vec::new()
                } else {
                    return Err(Box::new(edit_result::rejected(
                        call,
                        target.display.clone(),
                        t!(EDIT_MISSING_FILE, path = target.display.as_str()).to_string(),
                    )));
                }
            }
        };
        if !matches!(files::sniff(&bytes), files::FileKind::Text) {
            return Err(Box::new(edit_result::rejected(
                call,
                target.display.clone(),
                t!(BINARY_TARGET, path = target.display.as_str()).to_string(),
            )));
        }
        let original = match files::normalize(&bytes) {
            Some(original) => original,
            None => {
                return Err(Box::new(edit_result::rejected(
                    call,
                    target.display.clone(),
                    t!(BINARY_TARGET, path = target.display.as_str()).to_string(),
                )));
            }
        };
        let revision = files::revision(&bytes);
        let whole_read = self.full_reads.revision(&target.resolved) == Some(revision.clone());
        let mut delete = false;
        let new_text = match &target.payload {
            Payload::Exact(replacements) => {
                exact::resolve(&original.text, replacements, whole_read).map_err(|error| {
                    self.rejection(call, &target, error.message(&target.display))
                })?
            }
            Payload::Blocks(blocks) => {
                let replacements = search_replace::parse_blocks(blocks)
                    .map_err(|error| self.rejection(call, &target, error.message()))?;
                exact::resolve(&original.text, &replacements, whole_read).map_err(|error| {
                    self.rejection(call, &target, error.message(&target.display))
                })?
            }
            Payload::Skeleton(skeleton) => {
                if !whole_read {
                    return Err(self.rejection(
                        call,
                        &target,
                        t!(
                            super::super::strings::WHOLE_FILE_UNREAD,
                            path = target.display.as_str()
                        )
                        .to_string(),
                    ));
                }
                let config = self.configuration.get();
                let apply_effort = lazy::ApplyEffortKey::resolve(&config)
                    .map(ThinkingValue::as_f64)
                    .unwrap_or_else(|| {
                        if config.source(ThinkingKey::NAME).is_some() {
                            ThinkingKey::resolve(&config).as_f64()
                        } else {
                            self.thinking
                        }
                    });
                let request = lazy_prompt::request(
                    &self.apply_model,
                    &target.display,
                    &original.text,
                    skeleton,
                    apply_effort,
                );
                let apply_start = std::time::Instant::now();
                let response = match self.apply_provider.complete(&request).await {
                    Ok(response) => {
                        let usage = response.usage;
                        self.debug_log.record(
                            now,
                            DebugEventKind::ProviderRequested {
                                purpose: "apply".to_owned(),
                                model: self.apply_model.clone(),
                                duration_ms: apply_start.elapsed().as_millis() as u64,
                                outcome: "completed".to_owned(),
                                uncached_input_tokens: usage.map(|u| u.uncached_input),
                                cache_read_tokens: usage.map(|u| u.cache_read),
                                cache_write_tokens: usage.map(|u| u.cache_write),
                                output_tokens: usage.map(|u| u.output),
                                reasoning_tokens: usage.and_then(|u| u.reasoning),
                                cache_outcome: CacheOutcome::from_counts(
                                    usage.is_some(),
                                    usage.map(|u| u.cache_read),
                                ),
                                error_kind: None,
                            },
                        );
                        response
                    }
                    Err(error) => {
                        self.debug_log.record(
                            now,
                            DebugEventKind::ProviderRequested {
                                purpose: "apply".to_owned(),
                                model: self.apply_model.clone(),
                                duration_ms: apply_start.elapsed().as_millis() as u64,
                                outcome: "failed".to_owned(),
                                uncached_input_tokens: None,
                                cache_read_tokens: None,
                                cache_write_tokens: None,
                                output_tokens: None,
                                reasoning_tokens: None,
                                cache_outcome: CacheOutcome::Unavailable,
                                error_kind: Some(format!("{:?}", error.kind).to_lowercase()),
                            },
                        );
                        self.debug_log.record(
                            now,
                            DebugEventKind::Error {
                                operation: "edit_apply".to_owned(),
                                context: Some(target.display.clone()),
                                message: error.to_string(),
                            },
                        );
                        return Err(Box::new(edit_result::failed(
                            call,
                            target.display.clone(),
                            t!(EDIT_APPLY_FAILED, detail = error.to_string()).to_string(),
                        )));
                    }
                };
                let merged = response.text.and_then(|text| lazy::merged_content(&text));
                match merged {
                    Some(text) => text.replace("\r\n", "\n"),
                    None => {
                        return Err(Box::new(edit_result::failed(
                            call,
                            target.display.clone(),
                            t!(EDIT_APPLY_EMPTY).to_string(),
                        )));
                    }
                }
            }
            Payload::Patch(file) => {
                if file.delete {
                    delete = true;
                    String::new()
                } else {
                    patch::apply(&original.text, &file.hunks).map_err(|error| {
                        self.rejection(call, &target, error.message(&target.display))
                    })?
                }
            }
            Payload::Hashline(section) => {
                let live_tag = hashline::tag(&original.text);
                let snapshot = self.snapshots.head(&target.resolved);
                hashline::check(
                    &target.display,
                    snapshot.as_ref(),
                    section,
                    &original.text,
                    &live_tag,
                )
                .map_err(|failure| {
                    if let hashline::GuardFailure::Unseen { context, .. } = &failure
                        && let Some(snapshot) = &snapshot
                    {
                        let revealed: Vec<u64> = context
                            .lines()
                            .filter_map(|row| row.split(':').next()?.parse().ok())
                            .collect();
                        self.snapshots
                            .record_seen(&target.resolved, &snapshot.tag, &revealed);
                    }
                    self.rejection(call, &target, hashline::guard_message(&failure))
                })?;
                hashline::apply(&original.text, section).map_err(|error| {
                    self.rejection(
                        call,
                        &target,
                        hashline::apply_message(&target.display, &error),
                    )
                })?
            }
        };
        Ok(Prepared {
            target,
            original,
            revision,
            new_text,
            delete,
        })
    }

    fn rejection(&self, call: &ToolCall, target: &Target, message: String) -> Box<ToolResult> {
        Box::new(edit_result::rejected(call, target.display.clone(), message))
    }

    async fn commit(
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
                notices.push_str(&t!(
                    EDIT_STALE,
                    path = file.target.display.as_str(),
                    expected = file.revision.as_str(),
                    actual = current_revision.unwrap_or_default().as_str()
                ));
                notices.push('\n');
                writes.push(FileWrite {
                    path: file.target.display.clone(),
                    revision: file.revision.clone(),
                    committed: false,
                });
                continue;
            }
            let outcome = if file.delete {
                self.file_access.remove(&file.target.resolved).await
            } else {
                let bytes = files::encode(&file.original, &file.new_text);
                self.file_access
                    .write_atomic(&file.target.resolved, &bytes)
                    .await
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
            let new_revision = if committed && !file.delete {
                files::revision(&files::encode(&file.original, &file.new_text))
            } else {
                file.revision.clone()
            };
            writes.push(FileWrite {
                path: file.target.display.clone(),
                revision: new_revision,
                committed,
            });
            if committed {
                self.after_write(&file, mode);
                diff.push_str(&files::unified_diff(
                    &file.target.display,
                    &file.original.text,
                    &file.new_text,
                ));
            }
        }
        let bounded_output = bound_head(&diff, &DEFAULT_OUTPUT_LIMITS);
        let omission = bounded_output.omission;
        let bounded = bounded_output.text;
        let mut output_file = None;
        let mut output_unavailable = false;
        if omission.is_some() {
            let file_stem = format!("edit-{}", context.call_entry.0);
            let file_name = format!("{file_stem}.diff");
            let spool_path =
                session_output_directory(&self.workspace_root, &self.session_id).join(&file_name);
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
        let bounded = match (notices.is_empty(), bounded) {
            (true, text) => text,
            (false, Some(text)) => Some(format!("{notices}{text}")),
            (false, None) => Some(notices),
        };
        edit_result::committed(
            call,
            operation,
            mode.as_str(),
            writes,
            bounded,
            omission,
            output_file,
            output_unavailable,
        )
    }

    fn after_write(&self, file: &Prepared, mode: EditMode) {
        self.full_reads.forget(&file.target.resolved);
        if mode == EditMode::Hashline {
            let carried = self
                .snapshots
                .head(&file.target.resolved)
                .and_then(|snapshot| snapshot.seen)
                .map(|seen| {
                    let mut carried = std::collections::BTreeSet::new();
                    for run in files::line_runs(&file.original.text, &file.new_text) {
                        for offset in 0..run.len {
                            let old_line = (run.old_start + offset) as u64 + 1;
                            if seen.contains(&old_line) {
                                carried.insert((run.new_start + offset) as u64 + 1);
                            }
                        }
                    }
                    carried
                });
            self.snapshots
                .record_write(&file.target.resolved, &file.new_text, carried);
        } else {
            self.snapshots.invalidate(&file.target.resolved);
        }
    }
}

impl EditTool {
    async fn read_existing(&self, path: &Path) -> Result<Option<Vec<u8>>, String> {
        match self.file_access.read_bytes(path).await {
            Ok(bytes) => Ok(Some(bytes)),
            Err(ReadFailure::Io(source)) if source.kind() == std::io::ErrorKind::NotFound => {
                Ok(None)
            }
            Err(failure) => Err(failure.message()),
        }
    }
}
