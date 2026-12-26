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
        files::{
            FileAccess, FileStat, ImageFormat, LineRange, MAX_IMAGE_BYTES, ReadCoverage,
            ReadFailure, ScannedFile, ScannedText, TextEncoding, revision,
        },
        read::{
            image, read_arguments, read_result,
            strings::{
                READ_BINARY_RECORD, READ_BROKEN_SYMLINK, READ_DIRECTORY, READ_EMPTY_FILE,
                READ_EMPTY_FILE_PAST_OFFSET, READ_IMAGE_FAILED, READ_IMAGE_RECORD, READ_NOT_FOUND,
                READ_OFFSET_BEYOND_EOF, READ_PERMISSION_DENIED, READ_REPLACED_BYTES,
                READ_SPECIAL_FILE, READ_UTF16,
            },
        },
        results::{DEFAULT_OUTPUT_LIMITS, ImageRecord, OutputFileId, ServedFile, ToolResult},
    },
};

pub(crate) struct ReadTool {
    workspace_root: PathBuf,
    session_id: String,
    configuration: SharedConfiguration,
    read_coverage: ReadCoverage,
    snapshots: EditSnapshots,
    file_access: Arc<dyn FileAccess>,
}

impl ReadTool {
    pub(crate) fn new(
        workspace_root: &Path,
        session_id: &str,
        configuration: SharedConfiguration,
        read_coverage: ReadCoverage,
        snapshots: EditSnapshots,
        file_access: Arc<dyn FileAccess>,
    ) -> Self {
        Self {
            workspace_root: workspace_root.to_path_buf(),
            session_id: session_id.to_owned(),
            configuration,
            read_coverage,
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
        if let Some(result) = self.refusal(call, &resolved).await {
            return *result;
        }
        let range = LineRange {
            first: arguments.offset.unwrap_or(1),
            count: arguments.limit,
            limits: DEFAULT_OUTPUT_LIMITS,
        };
        match self.file_access.scan(&resolved, range).await {
            Ok(ScannedFile::Image(format)) => {
                self.serve_image(call, context, &resolved, format).await
            }
            Ok(ScannedFile::Binary { revision, bytes }) => read_result::record(
                call,
                display.clone(),
                t!(
                    READ_BINARY_RECORD,
                    path = display.as_str(),
                    bytes = bytes,
                    revision = revision.as_str()
                )
                .to_string(),
            ),
            Ok(ScannedFile::Text(text)) => self.serve_text(call, &resolved, text),
            Err(failure) => read_failure(call, display, &failure),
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

    async fn refusal(&self, call: &ToolCall, resolved: &Path) -> Option<Box<ToolResult>> {
        let display = self.display(resolved);
        let stat = match self.file_access.stat(resolved).await {
            Ok(stat) => stat,
            Err(message) => {
                return Some(Box::new(read_result::failed(call, display, message)));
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
                return Some(Box::new(permission_denied(call, display)));
            }
        };
        rejection.map(|message| Box::new(read_result::rejected(call, display, message)))
    }

    async fn serve_image(
        &self,
        call: &ToolCall,
        context: &ToolCallContext<'_>,
        resolved: &Path,
        format: ImageFormat,
    ) -> ToolResult {
        let display = self.display(resolved);
        let bytes = match self.file_access.read_bytes(resolved, MAX_IMAGE_BYTES).await {
            Ok(bytes) => bytes,
            Err(failure) => return read_failure(call, display, &failure),
        };
        let revision = revision(&bytes);
        let prepared = tokio::task::spawn_blocking(move || image::prepare(&bytes, format))
            .await
            .map_err(|_| t!(super::super::strings::TASK_FAILED).to_string());
        let prepared = match prepared {
            Ok(Ok(prepared)) => prepared,
            Ok(Err(detail)) | Err(detail) => {
                return read_result::failed(
                    call,
                    display,
                    t!(READ_IMAGE_FAILED, detail = detail.as_str()).to_string(),
                );
            }
        };
        let message = t!(
            READ_IMAGE_RECORD,
            path = display.as_str(),
            mime = prepared.mime.as_str(),
            width = prepared.width,
            height = prepared.height,
            bytes = prepared.bytes.len(),
            revision = revision.as_str()
        )
        .to_string();
        let extension = if prepared.mime == "image/jpeg" {
            "jpg"
        } else {
            "png"
        };
        let (output_file, output_unavailable) =
            self.save_image(context, extension, &prepared.bytes).await;
        read_result::image(
            call,
            display,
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

    fn serve_text(&self, call: &ToolCall, resolved: &Path, file: ScannedText) -> ToolResult {
        let display = self.display(resolved);
        let ScannedText {
            revision, served, ..
        } = &file;
        let total = served.total_lines;
        if served.first_line > total.max(1) {
            let offset = served.first_line;
            let message = if total == 0 {
                t!(READ_EMPTY_FILE_PAST_OFFSET, path = display, offset = offset)
            } else {
                t!(READ_OFFSET_BEYOND_EOF, offset = offset, total = total)
            };
            return read_result::rejected(call, display, message.to_string());
        }
        if total == 0 {
            self.read_coverage.record_whole(resolved, revision);
            let message = t!(READ_EMPTY_FILE, path = display, revision = revision).to_string();
            return read_result::record(call, display, message);
        }
        if !served.ends_inside_a_line() {
            let lines = (served.first_line, served.last_line);
            self.read_coverage
                .record_lines(resolved, revision, lines, total);
        }
        let hashline_mode = EditModeKey::resolve(&self.configuration.get()) == EditMode::Hashline;
        let body = if hashline_mode {
            let shown = hashline::format_body(&display, &hashline::tag(revision), served);
            self.snapshots.record_read(resolved, revision, &shown.whole);
            shown.text
        } else {
            served.text.clone()
        };
        let text = match encoding_note(&file) {
            Some(note) => format!("{}\n\n{note}", body.trim_end_matches('\n')),
            None => body,
        };
        read_result::body(
            call,
            text,
            ServedFile {
                path: display,
                revision: file.revision,
                first_line: file.served.first_line,
                last_line: file.served.last_line,
                total_lines: total,
            },
            file.served.omission,
        )
    }

    async fn save_image(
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

fn encoding_note(file: &ScannedText) -> Option<String> {
    match file.encoding {
        TextEncoding::Utf8 if file.replaced_bytes == 0 => None,
        TextEncoding::Utf8 => {
            Some(t!(READ_REPLACED_BYTES, count = file.replaced_bytes).to_string())
        }
        TextEncoding::Utf16LittleEndian | TextEncoding::Utf16BigEndian => {
            Some(t!(READ_UTF16).to_string())
        }
    }
}

fn permission_denied(call: &ToolCall, display: String) -> ToolResult {
    let message = t!(READ_PERMISSION_DENIED, path = display).to_string();
    read_result::failed(call, display, message)
}

fn read_failure(call: &ToolCall, display: String, failure: &ReadFailure) -> ToolResult {
    match failure {
        ReadFailure::Io(source) if source.kind() == std::io::ErrorKind::PermissionDenied => {
            permission_denied(call, display)
        }
        _ => read_result::failed(call, display, failure.message()),
    }
}
