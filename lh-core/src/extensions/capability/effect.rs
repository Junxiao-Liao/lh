use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use rust_i18n::t;
use serde_json::{Value as Json, json};

use tokio_util::sync::CancellationToken;

use crate::{
    configuration::SharedConfiguration,
    entry_tree::EntryOrdinal,
    extensions::{
        config_keys::resolve_config_json,
        lua::EffectHandler,
        manifest::{ConfigKeyDecl, Primitive, SecretDecl},
        strings::{
            EFFECT_DENIED, EFFECT_FAILED, EFFECT_UNAVAILABLE, EFFECT_UNDECLARED,
            EFFECT_WRITE_FILE_STALE,
        },
    },
    lua::MEMORY_LIMIT,
    project_state::{project_state_paths, session_output_file, session_output_recorded_path},
    provider::CredentialStore,
    session_events::{EventSink, SessionEvent, ToolProgress, ToolRole},
    store::TimestampMs,
    tools::{
        Action, Approver, Decision, ExecutionLocation, OutputFileId, OutputRecorder, OutputSpool,
        PathReadAction, PathWriteAction, PathWriteKind, PathWriteLocks, WebRequest,
        files::{self, FileAccess, HostFileAccess},
    },
};

use super::{exec::execute_command, fetch::execute_fetch};

const MAX_READ_FILE_BYTES: u64 = MEMORY_LIMIT as u64 / 2;
static NEXT_SAVED_OUTPUT: AtomicU64 = AtomicU64::new(1);

pub(super) struct SavedOutput {
    id: String,
    file_name: String,
    pub(super) path: PathBuf,
}

pub(crate) struct EffectContext<'a> {
    pub approver: Approver<'a>,
    pub role: ToolRole,
    pub call_entry: EntryOrdinal,
    pub workspace_root: PathBuf,
    pub session_id: String,
    pub output: &'a OutputRecorder,
    pub interrupt: Arc<AtomicBool>,
    pub cancel: CancellationToken,
    pub now: TimestampMs,
    pub progress: ToolProgress,
    pub write_locks: PathWriteLocks,
    pub configuration: Option<SharedConfiguration>,
    pub credentials: Option<CredentialStore>,
    pub mcp_manager: Option<Arc<crate::mcp::McpClientManager>>,
    pub events: Option<Arc<dyn EventSink>>,
}

impl EffectContext<'_> {
    pub(super) fn new_saved_output(&self, primitive: &str) -> SavedOutput {
        let number = NEXT_SAVED_OUTPUT.fetch_add(1, Ordering::Relaxed);
        let id = format!("ext-{primitive}-{}-{number}", self.call_entry.0);
        let file_name = format!("{id}.out");
        SavedOutput {
            path: session_output_file(&self.workspace_root, &self.session_id, &file_name),
            id,
            file_name,
        }
    }

    pub(super) async fn record_saved_output(
        &self,
        saved: SavedOutput,
        spool: OutputSpool,
    ) -> Result<String, String> {
        let id = OutputFileId::new(saved.id).map_err(|error| error.to_string())?;
        let recorded_path = session_output_recorded_path(&self.session_id, &saved.file_name);
        let recorded = spool
            .finish(self.output, &id, &recorded_path, self.now)
            .await
            .map_err(|error| error.to_string())?;
        Ok(recorded
            .resolved_in(&project_state_paths(&self.workspace_root))
            .path)
    }

    pub(super) fn web_request(&self, method: &str, url: String) -> Option<WebRequest> {
        matches!(self.role, ToolRole::WebSearch | ToolRole::WebFetch).then(|| WebRequest {
            method: method.to_owned(),
            url,
        })
    }

    pub(super) async fn authorize(&self, action: &Action) -> Result<(), String> {
        let decision = tokio::select! {
            biased;
            _ = self.cancel.cancelled() => return Err("interrupted".to_owned()),
            decision = self.approver.authorize(action, self.call_entry, self.now, &self.cancel) => decision,
        };
        match decision {
            Decision::Allowed { .. } => Ok(()),
            Decision::Denied { reason } => {
                Err(t!(EFFECT_DENIED, reason = reason.as_str()).to_string())
            }
        }
    }
}

pub(crate) struct EffectDispatcher<'a> {
    extension_name: String,
    declared: Vec<Primitive>,
    config_keys: Vec<ConfigKeyDecl>,
    secrets: Vec<SecretDecl>,
    context: Option<EffectContext<'a>>,
    hook_configuration: Option<SharedConfiguration>,
    hook_events: Option<Arc<dyn EventSink>>,
    side_effect_ran: bool,
}

impl<'a> EffectDispatcher<'a> {
    pub(crate) fn new(declared: Vec<Primitive>, context: Option<EffectContext<'a>>) -> Self {
        Self {
            extension_name: String::new(),
            declared,
            config_keys: Vec::new(),
            secrets: Vec::new(),
            context,
            hook_configuration: None,
            hook_events: None,
            side_effect_ran: false,
        }
    }

    pub(crate) fn new_for_hook(
        extension_name: String,
        declared: Vec<Primitive>,
        config_keys: Vec<ConfigKeyDecl>,
        configuration: SharedConfiguration,
        events: Arc<dyn EventSink>,
    ) -> Self {
        Self {
            extension_name,
            declared: declared
                .into_iter()
                .filter(|primitive| matches!(primitive, Primitive::Log))
                .collect(),
            config_keys,
            secrets: Vec::new(),
            context: None,
            hook_configuration: Some(configuration),
            hook_events: Some(events),
            side_effect_ran: false,
        }
    }

    pub(crate) fn side_effect_ran(&self) -> bool {
        self.side_effect_ran
    }

    pub(crate) fn with_metadata(
        mut self,
        extension_name: String,
        config_keys: Vec<ConfigKeyDecl>,
        secrets: Vec<SecretDecl>,
    ) -> Self {
        self.extension_name = extension_name;
        self.config_keys = config_keys;
        self.secrets = secrets;
        self
    }
}

#[async_trait::async_trait]
impl EffectHandler for EffectDispatcher<'_> {
    async fn handle(&mut self, primitive: &str, arguments: &Json) -> Result<Json, String> {
        if primitive == "get-config" {
            return self.get_config(arguments);
        }
        let parsed = Primitive::from_name(primitive)
            .ok_or_else(|| t!(EFFECT_UNDECLARED, name = primitive).to_string())?;
        if !self.declared.contains(&parsed) {
            return Err(t!(EFFECT_UNDECLARED, name = primitive).to_string());
        }
        let items = arguments.as_array().map_or(&[][..], Vec::as_slice);
        let context = match parsed {
            Primitive::Log => return self.log(items),
            _ => self
                .context
                .as_ref()
                .ok_or_else(|| t!(EFFECT_UNAVAILABLE, name = primitive).to_string())?,
        };
        let result = match parsed {
            Primitive::Log => return self.log(items),
            Primitive::Exec => execute_command(context, items).await,
            Primitive::ReadFile => self.read_file(context, items).await,
            Primitive::WriteFile => self.write_file(context, items).await,
            Primitive::Time => Ok(json!(context.now.0)),
            Primitive::Fetch => {
                execute_fetch(
                    &self.extension_name,
                    &self.secrets,
                    context.credentials.as_ref(),
                    context,
                    items,
                )
                .await
            }
            Primitive::Mcp => Box::pin(self.mcp(context, items)).await,
        };
        if result.is_ok()
            && matches!(
                parsed,
                Primitive::Exec | Primitive::WriteFile | Primitive::Fetch | Primitive::Mcp
            )
        {
            self.side_effect_ran = true;
        }
        result
    }
}

impl EffectDispatcher<'_> {
    fn get_config(&self, arguments: &Json) -> Result<Json, String> {
        let key_name = arguments
            .as_array()
            .and_then(|items| items.first())
            .and_then(Json::as_str)
            .ok_or_else(|| t!(crate::extensions::strings::EFFECT_GET_CONFIG_TYPE).to_string())?;
        let decl = self
            .config_keys
            .iter()
            .find(|decl| decl.name == key_name)
            .ok_or_else(|| {
                t!(
                    crate::extensions::strings::EFFECT_UNDECLARED_CONFIG_KEY,
                    name = self.extension_name.as_str(),
                    key = key_name
                )
                .to_string()
            })?;
        let configuration = self
            .context
            .as_ref()
            .and_then(|context| context.configuration.as_ref())
            .or(self.hook_configuration.as_ref())
            .map(SharedConfiguration::get);
        Ok(resolve_config_json(
            configuration.as_ref(),
            &self.extension_name,
            decl,
        ))
    }

    async fn mcp(&self, context: &EffectContext<'_>, items: &[Json]) -> Result<Json, String> {
        let manager = context
            .mcp_manager
            .as_ref()
            .ok_or_else(|| t!(EFFECT_UNAVAILABLE, name = "mcp").to_string())?;
        let spec = items
            .first()
            .ok_or_else(|| t!(EFFECT_UNAVAILABLE, name = "mcp").to_string())?;
        let max_sub_calls = crate::mcp::configured_max_sub_calls(
            context.configuration.as_ref(),
            &self.extension_name,
        );
        let trust = crate::mcp::default_trust_decider();
        let mcp_ctx = crate::mcp::McpCallContext {
            approver: context.approver,
            trust: trust.as_ref(),
            call_entry: context.call_entry,
            now: context.now,
            cancel: &context.cancel,
            default_idle_timeout: context
                .configuration
                .as_ref()
                .and_then(crate::mcp::configured_idle_timeout),
        };
        Box::pin(manager.dispatch_primitive(spec, max_sub_calls, &mcp_ctx)).await
    }

    async fn read_file(&self, context: &EffectContext<'_>, items: &[Json]) -> Result<Json, String> {
        let path = resolve_path(&context.workspace_root, items)?;
        let action = Action::PathRead(PathReadAction {
            path: path.clone(),
            location: ExecutionLocation::Host,
        });
        context.authorize(&action).await?;
        read_text(&path).await.map(Json::String).map_err(|detail| {
            t!(EFFECT_FAILED, name = "read-file", detail = detail.as_str()).to_string()
        })
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "no other tool call may write the file between the check and the write"
    )]
    async fn write_file(
        &self,
        context: &EffectContext<'_>,
        items: &[Json],
    ) -> Result<Json, String> {
        let path = resolve_path(&context.workspace_root, items)?;
        let content = items
            .get(1)
            .and_then(Json::as_str)
            .ok_or_else(|| t!(crate::extensions::strings::EFFECT_WRITE_FILE_CONTENT).to_string())?;
        let existing = match read_existing(&path).await {
            Ok(existing) => existing,
            Err(detail) => {
                let read = Action::PathRead(PathReadAction {
                    path,
                    location: ExecutionLocation::Host,
                });
                context.authorize(&read).await?;
                return Err(write_file_failure(&detail));
            }
        };
        let shown_path = path.strip_prefix(&context.workspace_root).unwrap_or(&path);
        let write = Action::PathWrite(PathWriteAction {
            path: path.clone(),
            location: ExecutionLocation::Host,
            kind: if existing.is_some() {
                PathWriteKind::Change
            } else {
                PathWriteKind::Create
            },
            diff: files::unified_diff(
                &shown_path.display().to_string(),
                &String::from_utf8_lossy(existing.as_deref().unwrap_or_default()),
                content,
            ),
        });
        context.authorize(&write).await?;
        let _guard = context.write_locks.lock(&path).await;
        if read_existing(&path).await.as_ref() != Ok(&existing) {
            return Err(write_file_failure(
                t!(EFFECT_WRITE_FILE_STALE, path = path.display().to_string()).as_ref(),
            ));
        }
        crate::project_state::write_atomic(&path, content.as_bytes())
            .map_err(|error| write_file_failure(&error.to_string()))?;
        Ok(Json::Bool(true))
    }

    fn log(&self, items: &[Json]) -> Result<Json, String> {
        let message = items
            .first()
            .and_then(Json::as_str)
            .ok_or_else(|| t!(crate::extensions::strings::EFFECT_LOG_MESSAGE).to_string())?;
        let sink = self
            .context
            .as_ref()
            .and_then(|context| context.events.as_ref())
            .or(self.hook_events.as_ref());
        if let Some(sink) = sink {
            let source = if self.extension_name.is_empty() {
                "extension".to_owned()
            } else {
                format!("extension:{}", self.extension_name)
            };
            sink.emit(SessionEvent::Diagnostic {
                source,
                message: message.to_owned(),
            });
        }
        Ok(Json::Bool(true))
    }
}

async fn read_text(path: &Path) -> Result<String, String> {
    let stat = HostFileAccess.stat(path).await?;
    if let Some(problem) = stat.why_not_a_file(&path.display().to_string()) {
        return Err(problem);
    }
    let bytes = HostFileAccess
        .read_bytes(path, MAX_READ_FILE_BYTES)
        .await
        .map_err(|failure| failure.message())?;
    String::from_utf8(bytes).map_err(|error| error.to_string())
}

async fn read_existing(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let stat = HostFileAccess.stat(path).await?;
    if let Some(problem) = stat.why_not_a_file(&path.display().to_string()) {
        return Err(problem);
    }
    match tokio::fs::read(path).await {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

fn write_file_failure(detail: &str) -> String {
    t!(EFFECT_FAILED, name = "write-file", detail = detail).to_string()
}

fn resolve_path(workspace_root: &Path, items: &[Json]) -> Result<PathBuf, String> {
    let path = items
        .first()
        .and_then(Json::as_str)
        .ok_or_else(|| t!(crate::extensions::strings::EFFECT_PATH_REQUIRED).to_string())?;
    let path = PathBuf::from(path);
    Ok(if path.is_absolute() {
        path
    } else {
        workspace_root.join(path)
    })
}
