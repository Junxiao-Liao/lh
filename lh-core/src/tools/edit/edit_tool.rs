use std::{
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
};

use crate::{
    configuration::SharedConfiguration,
    provider::{Provider, ToolCall},
    session_debug_log::SessionDebugLog,
    tools::{
        ExecutionLocation, Tool, ToolCallContext,
        array_argument::array_argument,
        edit::{
            edit_arguments, edit_result,
            hashline::EditSnapshots,
            mode::{EditMode, EditModeKey},
            schema,
        },
        files::{
            FileAccess, MAX_FILE_BYTES, PathWriteLocks, ReadCoverage, ReadFailure, WriteApproval,
        },
        results::ToolResult,
    },
};

pub(crate) struct EditTool {
    pub(super) workspace_root: PathBuf,
    pub(super) session_id: String,
    pub(super) configuration: SharedConfiguration,
    pub(super) read_coverage: ReadCoverage,
    pub(super) write_locks: PathWriteLocks,
    pub(super) snapshots: EditSnapshots,
    pub(super) apply_provider: Arc<dyn Provider>,
    pub(super) apply_model: Arc<RwLock<String>>,
    pub(super) thinking: f64,
    pub(super) file_access: Arc<dyn FileAccess>,
    pub(super) debug_log: Arc<SessionDebugLog>,
}

pub(crate) struct EditToolSpec<'a> {
    pub workspace_root: &'a Path,
    pub session_id: &'a str,
    pub configuration: SharedConfiguration,
    pub read_coverage: ReadCoverage,
    pub write_locks: PathWriteLocks,
    pub snapshots: EditSnapshots,
    pub apply_provider: Arc<dyn Provider>,
    pub apply_model: Arc<RwLock<String>>,
    pub file_access: Arc<dyn FileAccess>,
}

impl EditTool {
    pub(crate) fn new(spec: EditToolSpec<'_>) -> Self {
        Self {
            workspace_root: spec.workspace_root.to_path_buf(),
            session_id: spec.session_id.to_owned(),
            configuration: spec.configuration,
            read_coverage: spec.read_coverage,
            write_locks: spec.write_locks,
            snapshots: spec.snapshots,
            apply_provider: spec.apply_provider,
            apply_model: spec.apply_model,
            thinking: 0.0,
            file_access: spec.file_access,
            debug_log: SessionDebugLog::noop(),
        }
    }

    pub(crate) fn with_thinking(mut self, thinking: f64) -> Self {
        self.thinking = thinking;
        self
    }

    pub(crate) fn with_debug_log(mut self, debug_log: Arc<SessionDebugLog>) -> Self {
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
        let approval = WriteApproval {
            call,
            context,
            location: self.file_access.location(),
            operation: &operation,
        };
        let mut prepared = Vec::new();
        for target in targets {
            let path = target.resolved.clone();
            match self.prepare(call, target, context).await {
                Ok(file) => prepared.push(file),
                Err(failure) => return *approval.reveal_failure(&path, failure).await,
            }
        }
        for file in &prepared {
            if let Err(refusal) = approval.authorize(file.as_write()).await {
                return *refusal;
            }
        }
        self.commit(call, operation, mode, prepared, context).await
    }

    pub(super) async fn read_existing(&self, path: &Path) -> Result<Option<Vec<u8>>, String> {
        match self.file_access.read_bytes(path, MAX_FILE_BYTES).await {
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
            .as_object()
            .and_then(|object| array_argument(object, "files").ok().flatten())
            .map_or_default(|files| {
                files
                    .iter()
                    .filter_map(|file| {
                        let path = file.get("path")?;
                        path.as_str()
                    })
                    .map(str::to_owned)
                    .collect()
            }),
        EditMode::Patch => value
            .get("diff")
            .and_then(serde_json::Value::as_str)
            .and_then(|diff| super::patch::parse(diff).ok())
            .map_or_default(|files| files.into_iter().map(|file| file.path).collect()),
        EditMode::Hashline => value
            .get("input")
            .and_then(serde_json::Value::as_str)
            .and_then(|input| super::hashline::parse(input).ok())
            .map_or_default(|patch| {
                patch
                    .sections
                    .into_iter()
                    .map(|section| section.path)
                    .collect()
            }),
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
