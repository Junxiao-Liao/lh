use std::path::{Path, PathBuf};

use rust_i18n::t;

use crate::{
    project_memory::{
        EntryDraft, EntryUpdate, MemoryEntry, ProjectMemory, ProjectMemoryError, calendar_date,
        render_entry,
    },
    project_state::{session_output_file, session_output_recorded_path},
    provider::ToolCall,
    tools::{
        Action, Decision, MemoryWriteAction, MemoryWriteKind, Tool, ToolCallContext,
        files::{LineRange, revision, serve_lines},
        read::strings::READ_OFFSET_BEYOND_EOF,
        results::{
            DEFAULT_OUTPUT_LIMITS, ExternalOutput, OutputFileId, OutputFileReference, ServedFile,
            ToolResult, save_spool,
        },
    },
};

use super::{
    memory_arguments::{self, MemoryAction},
    memory_result,
};

pub(crate) struct MemoryTool {
    memory: ProjectMemory,
    workspace_root: PathBuf,
    session_id: String,
    read_only: bool,
}

impl MemoryTool {
    pub(crate) fn new(memory: ProjectMemory, workspace_root: &Path, session_id: &str) -> Self {
        Self {
            memory,
            workspace_root: workspace_root.to_path_buf(),
            session_id: session_id.to_owned(),
            read_only: false,
        }
    }

    pub(crate) fn read_only(
        memory: ProjectMemory,
        workspace_root: &Path,
        session_id: &str,
    ) -> Self {
        Self {
            memory,
            workspace_root: workspace_root.to_path_buf(),
            session_id: session_id.to_owned(),
            read_only: true,
        }
    }

    fn mode_name(&self) -> &'static str {
        if self.read_only {
            "read_only"
        } else {
            "writable"
        }
    }
}

#[async_trait::async_trait]
impl Tool for MemoryTool {
    fn name(&self) -> &str {
        "memory"
    }

    fn description(&self) -> &str {
        crate::prompts::memory_tool_definition()
            .mode(self.mode_name())
            .description()
    }

    fn input_schema(&self) -> serde_json::Value {
        let definition = crate::prompts::memory_tool_definition().mode(self.mode_name());
        if self.read_only {
            return serde_json::json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["search", "read"], "description": definition.param("action") },
                    "path": { "type": "string", "description": definition.param("path") },
                    "query": { "type": "string", "description": definition.param("query") },
                    "offset": { "type": "integer", "description": definition.param("offset") },
                    "limit": { "type": "integer", "description": definition.param("limit") }
                },
                "required": ["action"],
                "additionalProperties": false
            });
        }
        serde_json::json!({
            "type": "object",
            "properties": {
                "action": { "type": "string", "enum": ["remember", "update", "forget", "search", "read"], "description": definition.param("action") },
                "title": { "type": "string", "description": definition.param("title") },
                "type": { "type": "string", "enum": ["fact", "decision", "preference", "reference"], "description": definition.param("type") },
                "hook": { "type": "string", "description": definition.param("hook") },
                "body": { "type": "string", "description": definition.param("body") },
                "source": { "type": "string", "description": definition.param("source") },
                "path": { "type": "string", "description": definition.param("path") },
                "query": { "type": "string", "description": definition.param("query") },
                "offset": { "type": "integer", "description": definition.param("offset") },
                "limit": { "type": "integer", "description": definition.param("limit") }
            },
            "required": ["action"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let action = match memory_arguments::parse_arguments(&call.arguments) {
            Ok(action) => action,
            Err(error) => {
                return memory_result::rejected(call, call.arguments.clone(), error.message());
            }
        };
        if self.read_only
            && matches!(
                action,
                MemoryAction::Remember(_)
                    | MemoryAction::Update { .. }
                    | MemoryAction::Forget { .. }
            )
        {
            return memory_result::rejected(
                call,
                call.arguments.clone(),
                t!(super::strings::READ_ONLY).to_string(),
            );
        }
        match action {
            MemoryAction::Remember(draft) => self.remember(call, context, draft).await,
            MemoryAction::Update { path, changes } => {
                Box::pin(self.update(call, context, &path, changes)).await
            }
            MemoryAction::Forget { path } => self.forget(call, context, &path).await,
            MemoryAction::Search { query, limit } => match self.memory.search(&query).await {
                Ok(matches) => {
                    ExternalOutput {
                        text: memory_result::match_list(&query, &matches, limit),
                        file_prefix: "memory-search",
                        workspace_root: &self.workspace_root,
                        session_id: &self.session_id,
                    }
                    .attach_to(memory_result::search_result(call, &query), context)
                    .await
                }
                Err(error) => {
                    memory_result::failed(call, format!("search {query}"), error.to_string())
                }
            },
            MemoryAction::Read {
                path,
                offset,
                limit,
            } => self.read(call, context, &path, offset, limit).await,
        }
    }
}

impl MemoryTool {
    async fn remember(
        &self,
        call: &ToolCall,
        context: &ToolCallContext<'_>,
        draft: EntryDraft,
    ) -> ToolResult {
        let today = calendar_date(context.now);
        let preview = MemoryEntry {
            path: String::new(),
            title: draft.title.clone(),
            entry_type: draft.entry_type,
            hook: draft.hook.clone(),
            created: today.clone(),
            updated: today,
            source: draft.source.clone(),
            body: draft.body.clone(),
        };
        let review = Action::MemoryWrite(MemoryWriteAction {
            path: self.memory.entries_directory(),
            kind: MemoryWriteKind::Remember,
            entry_text: render_entry(&preview),
        });
        let decision = tokio::select! {
            biased;
            _ = context.cancel.cancelled() => {
                return crate::tools::interrupted_tool_result(call, crate::tools::ExecutionLocation::Host);
            }
            decision = context.approval.authorize(&review, context.call_entry, context.now, &context.cancel) => decision,
        };
        if let Decision::Denied { reason } = decision {
            return memory_result::rejected(call, "remember".to_owned(), reason);
        }
        match self.memory.remember(draft, context.now).await {
            Ok(entry) => memory_result::saved(call, &entry),
            Err(error) => write_failure(call, "remember".to_owned(), &error),
        }
    }

    async fn update(
        &self,
        call: &ToolCall,
        context: &ToolCallContext<'_>,
        path: &str,
        changes: EntryUpdate,
    ) -> ToolResult {
        let current = match self.memory.read(path).await {
            Ok(entry) => entry,
            Err(error) => return read_failure(call, path, &error),
        };
        let mut preview = current.clone();
        changes.apply(&mut preview);
        preview.updated = calendar_date(context.now);
        if let Some(result) = self
            .authorize_write(
                call,
                context,
                path,
                MemoryWriteKind::Update,
                &render_entry(&preview),
            )
            .await
        {
            return result;
        }
        match self.memory.update(path, changes, context.now).await {
            Ok(entry) => memory_result::updated(call, &entry),
            Err(error) => write_failure(call, path.to_owned(), &error),
        }
    }

    async fn forget(
        &self,
        call: &ToolCall,
        context: &ToolCallContext<'_>,
        path: &str,
    ) -> ToolResult {
        let current = match self.memory.read(path).await {
            Ok(entry) => entry,
            Err(error) => return read_failure(call, path, &error),
        };
        if let Some(result) = self
            .authorize_write(
                call,
                context,
                path,
                MemoryWriteKind::Forget,
                &render_entry(&current),
            )
            .await
        {
            return result;
        }
        match self.memory.forget(path).await {
            Ok(()) => memory_result::forgotten(call, path),
            Err(error) => write_failure(call, path.to_owned(), &error),
        }
    }

    async fn authorize_write(
        &self,
        call: &ToolCall,
        context: &ToolCallContext<'_>,
        path: &str,
        kind: MemoryWriteKind,
        entry_text: &str,
    ) -> Option<ToolResult> {
        let review = Action::MemoryWrite(MemoryWriteAction {
            path: self.memory.entry_path(path),
            kind,
            entry_text: entry_text.to_owned(),
        });
        let decision = tokio::select! {
            biased;
            _ = context.cancel.cancelled() => {
                return Some(crate::tools::interrupted_tool_result(call, crate::tools::ExecutionLocation::Host));
            }
            decision = context.approval.authorize(&review, context.call_entry, context.now, &context.cancel) => decision,
        };
        match decision {
            Decision::Denied { reason } => {
                Some(memory_result::rejected(call, path.to_owned(), reason))
            }
            Decision::Allowed { .. } => None,
        }
    }

    async fn read(
        &self,
        call: &ToolCall,
        context: &ToolCallContext<'_>,
        path: &str,
        offset: Option<u64>,
        limit: Option<u64>,
    ) -> ToolResult {
        let entry = match self.memory.read(path).await {
            Ok(entry) => entry,
            Err(error) => return read_failure(call, path, &error),
        };
        let range = LineRange {
            first: offset.unwrap_or(1),
            count: limit,
            limits: DEFAULT_OUTPUT_LIMITS,
        };
        let served = serve_lines(&entry.body, range);
        if served.first_line > served.total_lines {
            return memory_result::rejected(
                call,
                path.to_owned(),
                t!(
                    READ_OFFSET_BEYOND_EOF,
                    offset = served.first_line,
                    total = served.total_lines
                )
                .to_string(),
            );
        }
        let header = format!(
            "title: {}\ntype: {}\nhook: {}\ncreated: {}\nupdated: {}\nsource: {}\n\n",
            entry.title,
            entry.entry_type.as_str(),
            entry.hook,
            entry.created,
            entry.updated,
            entry.source
        );
        let (output_file, output_unavailable) = if served.omission.is_some() {
            self.spool(context, &entry).await
        } else {
            (None, false)
        };
        memory_result::read_body(
            call,
            memory_result::MemoryReadBody {
                entry: &entry,
                text: format!("{header}{}", served.text),
                served: ServedFile {
                    path: entry.path.clone(),
                    revision: revision(entry.body.as_bytes()),
                    first_line: served.first_line,
                    last_line: served.last_line,
                    total_lines: served.total_lines,
                },
                omission: served.omission,
                output_file,
                output_unavailable,
            },
        )
    }

    async fn spool(
        &self,
        context: &ToolCallContext<'_>,
        entry: &MemoryEntry,
    ) -> (Option<OutputFileReference>, bool) {
        let file_stem = format!("memory-{}", context.call_entry.0);
        let file_name = format!("{file_stem}.md");
        let spool_path = session_output_file(&self.workspace_root, &self.session_id, &file_name);
        let recorded = session_output_recorded_path(&self.session_id, &file_name);
        match OutputFileId::new(&file_stem) {
            Ok(id) => match save_spool(
                &spool_path,
                render_entry(entry).as_bytes(),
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

fn write_failure(call: &ToolCall, operation: String, error: &ProjectMemoryError) -> ToolResult {
    match error {
        ProjectMemoryError::IndexFailed { .. } => {
            memory_result::partial(call, operation, error.to_string())
        }
        ProjectMemoryError::Io { .. } => memory_result::failed(call, operation, error.to_string()),
        _ => memory_result::rejected(call, operation, error.to_string()),
    }
}

fn read_failure(call: &ToolCall, path: &str, error: &ProjectMemoryError) -> ToolResult {
    match error {
        ProjectMemoryError::Io { .. } => {
            memory_result::failed(call, path.to_owned(), error.to_string())
        }
        _ => memory_result::rejected(call, path.to_owned(), error.to_string()),
    }
}
