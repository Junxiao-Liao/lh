use std::path::{Path, PathBuf};

use rust_i18n::t;

use crate::{
    project_memory::{
        EntryDraft, EntryUpdate, MemoryEntry, ProjectMemory, ProjectMemoryError, calendar_date,
        render_entry,
    },
    project_state::{session_output_directory, session_output_recorded_path},
    provider::ToolCall,
    tools::{
        Action, Decision, MemoryWriteAction, Tool, ToolCallContext,
        files::revision,
        read::{range, strings::READ_OFFSET_BEYOND_EOF},
        results::{
            DEFAULT_OUTPUT_LIMITS, OutputFileId, OutputFileReference, ServedFile, ToolResult,
            save_spool,
        },
    },
};

use super::{
    memory_arguments::{self, MemoryAction},
    memory_result,
};

const SEARCH_LIMIT: usize = 20;

pub struct MemoryTool {
    memory: ProjectMemory,
    workspace_root: PathBuf,
    session_id: String,
}

impl MemoryTool {
    pub fn new(memory: ProjectMemory, workspace_root: &Path, session_id: &str) -> Self {
        Self {
            memory,
            workspace_root: workspace_root.to_path_buf(),
            session_id: session_id.to_owned(),
        }
    }
}

#[async_trait::async_trait]
impl Tool for MemoryTool {
    fn name(&self) -> &str {
        "memory"
    }

    fn description(&self) -> &str {
        "Maintain project memory: durable project knowledge for future sessions, stored as \
         Markdown entries under .agents/memory/. Actions: remember creates an entry (title, \
         type, hook, body, source); update revises one entry by path; forget removes one entry \
         by exact path; search finds entries by text and returns index lines without bodies; \
         read loads one entry's body by path with offset/limit continuation. Entry types: fact \
         (non-derivable project state or constraint), decision (a chosen approach and its \
         reason), preference (a project-scoped working preference and its reason), reference \
         (an external system pointer and its purpose). Record why something matters, not \
         procedures, code structure or task progress. Every write is reviewed before it lands. \
         Never store credentials, tokens, private keys, personal data or cross-project \
         preferences; no global memory exists. Give each entry a durable source - a user \
         statement, a file path and line, a dated observation or an external reference - and \
         never invent it; keep the hook to one line. Before relying on a changeable fact, \
         verify it against current files, Git state or the user; update or forget entries that \
         no longer hold, and update duplicates rather than appending. The index in your \
         context lists every entry; load bodies with read."
    }

    fn input_schema(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "action": { "type": "string", "enum": ["remember", "update", "forget", "search", "read"] },
                "title": { "type": "string" },
                "type": { "type": "string", "enum": ["fact", "decision", "preference", "reference"] },
                "hook": { "type": "string" },
                "body": { "type": "string" },
                "source": { "type": "string" },
                "path": { "type": "string" },
                "query": { "type": "string" },
                "offset": { "type": "number" },
                "limit": { "type": "number" }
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
        match action {
            MemoryAction::Remember(draft) => self.remember(call, context, draft).await,
            MemoryAction::Update { path, changes } => {
                self.update(call, context, &path, changes).await
            }
            MemoryAction::Forget { path } => self.forget(call, context, &path).await,
            MemoryAction::Search { query } => {
                match self.memory.search(&query, SEARCH_LIMIT).await {
                    Ok(matches) => memory_result::search_results(call, &query, &matches),
                    Err(error) => {
                        memory_result::failed(call, format!("search {query}"), error.to_string())
                    }
                }
            }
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
            entry_text: render_entry(&preview),
        });
        let decision = tokio::select! {
            biased;
            _ = context.cancel.cancelled() => {
                return crate::tools::interrupted_tool_result(call, crate::tools::ExecutionLocation::Host);
            }
            decision = context.approval.authorize(&review, context.call_entry, context.now) => decision,
        };
        if let Decision::Denied { reason } = decision {
            return memory_result::rejected(call, "remember".to_owned(), reason);
        }
        match self.memory.remember(draft, context.now).await {
            Ok(entry) => memory_result::saved(call, &entry),
            Err(error) => write_failure(call, "remember".to_owned(), error),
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
            Err(error) => return read_failure(call, path, error),
        };
        let mut preview = current.clone();
        changes.apply(&mut preview);
        preview.updated = calendar_date(context.now);
        if let Some(result) = self
            .authorize_write(call, context, path, &render_entry(&preview))
            .await
        {
            return result;
        }
        match self.memory.update(path, changes, context.now).await {
            Ok(entry) => memory_result::updated(call, &entry),
            Err(error) => write_failure(call, path.to_owned(), error),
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
            Err(error) => return read_failure(call, path, error),
        };
        if let Some(result) = self
            .authorize_write(call, context, path, &render_entry(&current))
            .await
        {
            return result;
        }
        match self.memory.forget(path).await {
            Ok(()) => memory_result::forgotten(call, path),
            Err(error) => write_failure(call, path.to_owned(), error),
        }
    }

    async fn authorize_write(
        &self,
        call: &ToolCall,
        context: &ToolCallContext<'_>,
        path: &str,
        entry_text: &str,
    ) -> Option<ToolResult> {
        let review = Action::MemoryWrite(MemoryWriteAction {
            path: self.memory.entry_path(path),
            entry_text: entry_text.to_owned(),
        });
        let decision = tokio::select! {
            biased;
            _ = context.cancel.cancelled() => {
                return Some(crate::tools::interrupted_tool_result(call, crate::tools::ExecutionLocation::Host));
            }
            decision = context.approval.authorize(&review, context.call_entry, context.now) => decision,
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
            Err(error) => return read_failure(call, path, error),
        };
        let served = match range::serve(&entry.body, offset, limit, &DEFAULT_OUTPUT_LIMITS) {
            Ok(served) => served,
            Err(range::RangeError::OffsetBeyondEof { offset, total }) => {
                return memory_result::rejected(
                    call,
                    path.to_owned(),
                    t!(READ_OFFSET_BEYOND_EOF, offset = offset, total = total).to_string(),
                );
            }
        };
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
            &entry,
            format!("{header}{}", served.text),
            ServedFile {
                path: entry.path.clone(),
                revision: revision(entry.body.as_bytes()),
                first_line: served.first_line,
                last_line: served.last_line,
                total_lines: served.total_lines,
            },
            served.omission,
            output_file,
            output_unavailable,
        )
    }

    async fn spool(
        &self,
        context: &ToolCallContext<'_>,
        entry: &MemoryEntry,
    ) -> (Option<OutputFileReference>, bool) {
        let file_stem = format!("memory-{}", context.call_entry.0);
        let file_name = format!("{file_stem}.md");
        let spool_path =
            session_output_directory(&self.workspace_root, &self.session_id).join(&file_name);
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

fn write_failure(call: &ToolCall, operation: String, error: ProjectMemoryError) -> ToolResult {
    match error {
        ProjectMemoryError::IndexFailed { .. } => {
            memory_result::partial(call, operation, error.to_string())
        }
        ProjectMemoryError::Io { .. } => memory_result::failed(call, operation, error.to_string()),
        _ => memory_result::rejected(call, operation, error.to_string()),
    }
}

fn read_failure(call: &ToolCall, path: &str, error: ProjectMemoryError) -> ToolResult {
    match error {
        ProjectMemoryError::Io { .. } => {
            memory_result::failed(call, path.to_owned(), error.to_string())
        }
        _ => memory_result::rejected(call, path.to_owned(), error.to_string()),
    }
}
