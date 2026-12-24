use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use rust_i18n::t;

use crate::{
    configuration::SharedConfiguration,
    project_state::{session_output_file, session_output_recorded_path},
    provider::ToolCall,
    tools::{
        Action, Decision, ExecutionLocation, PathReadAction, Tool, ToolCallContext,
        edit::{
            EditMode, EditModeKey,
            hashline::{self, EditSnapshots},
        },
        files::{self, FileAccess, FileKind, FileStat, FullReads},
        read::{
            image,
            range::{self, RangeError},
            read_arguments, read_result,
            strings::{
                READ_BINARY_RECORD, READ_BROKEN_SYMLINK, READ_DIRECTORY, READ_EMPTY_FILE,
                READ_EMPTY_FILE_PAST_OFFSET, READ_IMAGE_FAILED, READ_IMAGE_RECORD, READ_NOT_FOUND,
                READ_OFFSET_BEYOND_EOF, READ_PERMISSION_DENIED, READ_SPECIAL_FILE,
            },
        },
        results::{DEFAULT_OUTPUT_LIMITS, ImageRecord, OutputFileId, ServedFile, ToolResult},
    },
};

pub(crate) struct ReadTool {
    workspace_root: PathBuf,
    session_id: String,
    configuration: SharedConfiguration,
    full_reads: FullReads,
    snapshots: EditSnapshots,
    file_access: Arc<dyn FileAccess>,
}

impl ReadTool {
    pub(crate) fn new(
        workspace_root: &Path,
        session_id: &str,
        configuration: SharedConfiguration,
        full_reads: FullReads,
        snapshots: EditSnapshots,
        file_access: Arc<dyn FileAccess>,
    ) -> Self {
        Self {
            workspace_root: workspace_root.to_path_buf(),
            session_id: session_id.to_owned(),
            configuration,
            full_reads,
            snapshots,
            file_access,
        }
    }
}

#[async_trait::async_trait]
impl Tool for ReadTool {
    fn name(&self) -> &str {
        "read"
    }

    fn description(&self) -> &str {
        crate::prompts::read_tool_definition().description()
    }

    fn input_schema(&self) -> serde_json::Value {
        let definition = crate::prompts::read_tool_definition();
        serde_json::json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": definition.param("path") },
                "offset": { "type": "integer", "description": definition.param("offset") },
                "limit": { "type": "integer", "description": definition.param("limit") }
            },
            "required": ["path"],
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

impl ReadTool {
    async fn execute_inner(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let arguments = match read_arguments::parse_arguments(&call.arguments) {
            Ok(arguments) => arguments,
            Err(error) => {
                return read_result::rejected(call, call.arguments.clone(), error.message());
            }
        };
        let Ok(resolved) =
            crate::tools::approval::resolve_path(&self.workspace_root, &arguments.path)
        else {
            return read_result::rejected(
                call,
                arguments.path.clone(),
                t!(
                    super::super::strings::PATH_FAILED,
                    path = arguments.path.as_str()
                )
                .to_string(),
            );
        };
        let display = self.display(&resolved);
        let action = Action::PathRead(PathReadAction {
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
            return read_result::rejected(call, display, reason);
        }
        let bytes = match self.load(call, &resolved).await {
            Ok(bytes) => bytes,
            Err(result) => return *result,
        };
        let revision = files::revision(&bytes);
        match files::sniff(&bytes) {
            FileKind::Image(format) => {
                self.serve_image(
                    call,
                    context,
                    ImagePayload {
                        display: &display,
                        bytes: &bytes,
                        format,
                        revision: &revision,
                    },
                )
                .await
            }
            FileKind::Binary => read_result::record(
                call,
                display.clone(),
                t!(
                    READ_BINARY_RECORD,
                    path = display.as_str(),
                    bytes = bytes.len(),
                    revision = revision.as_str()
                )
                .to_string(),
            ),
            FileKind::Text => {
                self.serve_text(
                    call,
                    context,
                    TextPayload {
                        resolved: &resolved,
                        bytes: &bytes,
                        revision: &revision,
                        arguments: &arguments,
                    },
                )
                .await
            }
        }
    }
}

impl ReadTool {
    fn display(&self, resolved: &Path) -> String {
        resolved.strip_prefix(&self.workspace_root).map_or_else(
            |_| resolved.display().to_string(),
            |relative| relative.display().to_string(),
        )
    }

    async fn load(&self, call: &ToolCall, resolved: &Path) -> Result<Vec<u8>, Box<ToolResult>> {
        let display = self.display(resolved);
        let stat = match self.file_access.stat(resolved).await {
            Ok(stat) => stat,
            Err(message) => {
                return Err(Box::new(read_result::failed(call, display, message)));
            }
        };
        let rejection = match &stat {
            FileStat::RegularFile => None,
            FileStat::Directory => Some(t!(READ_DIRECTORY, path = display.as_str()).to_string()),
            FileStat::NotFound => Some(t!(READ_NOT_FOUND, path = display.as_str()).to_string()),
            FileStat::BrokenSymlink { target } => Some(
                t!(
                    READ_BROKEN_SYMLINK,
                    path = display.as_str(),
                    target = target.display().to_string()
                )
                .to_string(),
            ),
            FileStat::SpecialFile { kind } => Some(
                t!(
                    READ_SPECIAL_FILE,
                    path = display.as_str(),
                    kind = kind.as_str()
                )
                .to_string(),
            ),
            FileStat::PermissionDenied => {
                return Err(Box::new(read_result::failed(
                    call,
                    display.clone(),
                    t!(READ_PERMISSION_DENIED, path = display.as_str()).to_string(),
                )));
            }
        };
        if let Some(message) = rejection {
            return Err(Box::new(read_result::rejected(call, display, message)));
        }
        match self.file_access.read_bytes(resolved).await {
            Ok(bytes) => Ok(bytes),
            Err(failure) => {
                let message = match &failure {
                    files::ReadFailure::Io(source)
                        if source.kind() == std::io::ErrorKind::PermissionDenied =>
                    {
                        t!(READ_PERMISSION_DENIED, path = display.as_str()).to_string()
                    }
                    _ => failure.message(),
                };
                Err(Box::new(read_result::failed(call, display, message)))
            }
        }
    }

    async fn serve_image(
        &self,
        call: &ToolCall,
        context: &ToolCallContext<'_>,
        payload: ImagePayload<'_>,
    ) -> ToolResult {
        let owned = payload.bytes.to_vec();
        let format = payload.format;
        let prepared = tokio::task::spawn_blocking(move || image::prepare(&owned, format))
            .await
            .map_err(|_| t!(super::super::strings::TASK_FAILED).to_string());
        let prepared = match prepared {
            Ok(Ok(prepared)) => prepared,
            Ok(Err(detail)) | Err(detail) => {
                return read_result::failed(
                    call,
                    payload.display.to_owned(),
                    t!(READ_IMAGE_FAILED, detail = detail.as_str()).to_string(),
                );
            }
        };
        let message = t!(
            READ_IMAGE_RECORD,
            path = payload.display,
            mime = prepared.mime.as_str(),
            width = prepared.width,
            height = prepared.height,
            bytes = prepared.bytes.len(),
            revision = payload.revision
        )
        .to_string();
        let extension = if prepared.mime == "image/jpeg" {
            "jpg"
        } else {
            "png"
        };
        let (output_file, output_unavailable) =
            self.spool(context, extension, &prepared.bytes).await;
        read_result::image(
            call,
            payload.display.to_owned(),
            message,
            ImageRecord {
                mime: prepared.mime,
                width: prepared.width,
                height: prepared.height,
            },
            output_file,
            output_unavailable,
        )
    }

    async fn serve_text(
        &self,
        call: &ToolCall,
        context: &ToolCallContext<'_>,
        payload: TextPayload<'_>,
    ) -> ToolResult {
        let display = self.display(payload.resolved);
        let display = display.as_str();
        let Some(file_text) = files::normalize(payload.bytes) else {
            return read_result::record(
                call,
                display.to_owned(),
                t!(
                    READ_BINARY_RECORD,
                    path = display,
                    bytes = payload.bytes.len(),
                    revision = payload.revision
                )
                .to_string(),
            );
        };
        if file_text.text.is_empty() {
            let offset = payload.arguments.offset.unwrap_or(1);
            if offset > 1 {
                return read_result::rejected(
                    call,
                    display.to_owned(),
                    t!(READ_EMPTY_FILE_PAST_OFFSET, path = display, offset = offset).to_string(),
                );
            }
            self.full_reads.record(payload.resolved, payload.revision);
            return read_result::record(
                call,
                display.to_owned(),
                t!(READ_EMPTY_FILE, path = display, revision = payload.revision).to_string(),
            );
        }
        let served = match range::serve(
            &file_text.text,
            payload.arguments.offset,
            payload.arguments.limit,
            &DEFAULT_OUTPUT_LIMITS,
        ) {
            Ok(served) => served,
            Err(RangeError::OffsetBeyondEof { offset, total }) => {
                return read_result::rejected(
                    call,
                    display.to_owned(),
                    t!(READ_OFFSET_BEYOND_EOF, offset = offset, total = total).to_string(),
                );
            }
        };
        let hashline_mode = EditModeKey::resolve(&self.configuration.get()) == EditMode::Hashline;
        let output_text = if hashline_mode {
            let tag = hashline::tag(&file_text.text);
            let all = files::lines(&file_text.text);
            let from = (served.first_line - 1) as usize;
            let to = served.last_line as usize;
            let displayed = all.get(from..to.min(all.len())).unwrap_or_default();
            let (text, seen) = hashline::format_body(display, &tag, displayed, served.first_line);
            self.snapshots
                .record_read(payload.resolved, &file_text.text, seen);
            text
        } else {
            served.text.clone()
        };
        if served.whole_file {
            self.full_reads.record(payload.resolved, payload.revision);
        }
        let (output_file, output_unavailable) = if served.omission.is_some() {
            self.spool(context, "txt", payload.bytes).await
        } else {
            (None, false)
        };
        read_result::body(
            call,
            read_result::ReadBody {
                operation: display.to_owned(),
                text: output_text,
                served: ServedFile {
                    path: display.to_owned(),
                    revision: payload.revision.to_owned(),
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
        extension: &str,
        bytes: &[u8],
    ) -> (Option<crate::tools::results::OutputFileReference>, bool) {
        let file_stem = format!("read-{}", context.call_entry.0);
        let file_name = format!("{file_stem}.{extension}");
        let spool_path = session_output_file(&self.workspace_root, &self.session_id, &file_name);
        let recorded = session_output_recorded_path(&self.session_id, &file_name);
        match OutputFileId::new(&file_stem) {
            Ok(id) => match crate::tools::results::save_spool(
                &spool_path,
                bytes,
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

struct ImagePayload<'a> {
    display: &'a str,
    bytes: &'a [u8],
    format: files::ImageFormat,
    revision: &'a str,
}

struct TextPayload<'a> {
    resolved: &'a Path,
    bytes: &'a [u8],
    revision: &'a str,
    arguments: &'a read_arguments::ReadArguments,
}
