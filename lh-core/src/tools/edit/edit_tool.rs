use std::{
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
};

use crate::{
    configuration::SharedConfiguration,
    provider::{Provider, ToolCall},
    session_debug_log::SessionDebugLog,
    tools::{
        Action, Decision, ExecutionLocation, PathWriteAction, Tool, ToolCallContext,
        edit::{
            edit_arguments, edit_result,
            hashline::EditSnapshots,
            mode::{EditMode, EditModeKey},
            schema,
        },
        files::{FileAccess, FullReads, PathWriteLocks, ReadFailure},
        results::ToolResult,
    },
};

pub struct EditTool {
    pub(super) workspace_root: PathBuf,
    pub(super) session_id: String,
    pub(super) configuration: SharedConfiguration,
    pub(super) full_reads: FullReads,
    pub(super) write_locks: PathWriteLocks,
    pub(super) snapshots: EditSnapshots,
    pub(super) apply_provider: Arc<dyn Provider>,
    pub(super) apply_model: Arc<RwLock<String>>,
    pub(super) thinking: f64,
    pub(super) file_access: Arc<dyn FileAccess>,
    pub(super) debug_log: Arc<SessionDebugLog>,
}

pub struct EditToolSpec<'a> {
    pub workspace_root: &'a Path,
    pub session_id: &'a str,
    pub configuration: SharedConfiguration,
    pub full_reads: FullReads,
    pub write_locks: PathWriteLocks,
    pub snapshots: EditSnapshots,
    pub apply_provider: Arc<dyn Provider>,
    pub apply_model: Arc<RwLock<String>>,
    pub file_access: Arc<dyn FileAccess>,
}

impl EditTool {
    pub fn new(spec: EditToolSpec<'_>) -> Self {
        Self {
            workspace_root: spec.workspace_root.to_path_buf(),
            session_id: spec.session_id.to_owned(),
            configuration: spec.configuration,
            full_reads: spec.full_reads,
            write_locks: spec.write_locks,
            snapshots: spec.snapshots,
            apply_provider: spec.apply_provider,
            apply_model: spec.apply_model,
            thinking: 0.0,
            file_access: spec.file_access,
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

    async fn execute_inner(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let mode = EditModeKey::resolve(&self.configuration.get());
        let arguments = match edit_arguments::parse_arguments(mode, &call.arguments) {
            Ok(arguments) => arguments,
            Err(error) => {
                return edit_result::rejected(
                    call,
                    operation_label(mode, &call.arguments),
                    error.message(),
                );
            }
        };
        let targets = match self.targets(arguments) {
            Ok(targets) => targets,
            Err(message) => {
                return edit_result::rejected(
                    call,
                    operation_label(mode, &call.arguments),
                    message,
                );
            }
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
            let decision = tokio::select! {
                biased;
                _ = context.cancel.cancelled() => {
                    return crate::tools::interrupted_tool_result(call, self.file_access.location());
                }
                decision = context.approval.authorize(&action, context.call_entry, context.now, &context.cancel) => decision,
            };
            if let Decision::Denied { reason } = decision {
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

    pub(super) async fn read_existing(&self, path: &Path) -> Result<Option<Vec<u8>>, String> {
        match self.file_access.read_bytes(path).await {
            Ok(bytes) => Ok(Some(bytes)),
            Err(ReadFailure::Io(source)) if source.kind() == std::io::ErrorKind::NotFound => {
                Ok(None)
            }
            Err(failure) => Err(failure.message()),
        }
    }
}

fn operation_label(mode: EditMode, arguments: &str) -> String {
    let paths = extract_paths(mode, arguments);
    if paths.is_empty() {
        mode.as_str().to_owned()
    } else {
        format!("{}: {}", mode.as_str(), paths.join(", "))
    }
}

fn extract_paths(mode: EditMode, arguments: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(arguments) else {
        return Vec::new();
    };
    match mode {
        EditMode::Exact | EditMode::SearchReplace | EditMode::Lazy => value
            .get("files")
            .and_then(serde_json::Value::as_array)
            .map(|files| {
                files
                    .iter()
                    .filter_map(|file| file.get("path").and_then(|path| path.as_str()))
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
        EditMode::Patch => value
            .get("diff")
            .and_then(serde_json::Value::as_str)
            .and_then(|diff| super::patch::parse(diff).ok())
            .map(|files| files.into_iter().map(|file| file.path).collect())
            .unwrap_or_default(),
        EditMode::Hashline => value
            .get("input")
            .and_then(serde_json::Value::as_str)
            .and_then(|input| super::hashline::parse(input).ok())
            .map(|patch| {
                patch
                    .sections
                    .into_iter()
                    .map(|section| section.path)
                    .collect()
            })
            .unwrap_or_default(),
    }
}

#[async_trait::async_trait]
impl Tool for EditTool {
    fn name(&self) -> &str {
        "edit"
    }

    fn description(&self) -> &str {
        schema::description(EditModeKey::resolve(&self.configuration.get()))
    }

    fn input_schema(&self) -> serde_json::Value {
        schema::input_schema(EditModeKey::resolve(&self.configuration.get()))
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
