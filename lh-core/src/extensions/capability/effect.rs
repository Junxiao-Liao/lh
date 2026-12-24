use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};

use rust_i18n::t;
use serde_json::{Value as Json, json};

use tokio_util::sync::CancellationToken;

use crate::{
    configuration::SharedConfiguration,
    entry_tree::EntryOrdinal,
    extensions::{
        config_keys::{extension_config_key_name, parse_config_json},
        lua::EffectHandler,
        manifest::{ConfigKeyDecl, Primitive, SecretDecl},
        strings::{EFFECT_DENIED, EFFECT_FAILED, EFFECT_UNAVAILABLE, EFFECT_UNDECLARED},
    },
    provider::CredentialStore,
    session_events::{EventSink, SessionEvent, ToolProgress},
    store::TimestampMs,
    tools::{
        Action, Approver, CommandAction, CommandEnvironment, DEFAULT_OUTPUT_LIMITS,
        DEFAULT_TIMEOUT_SECONDS, Decision, ExecutionLocation, OutputRecorder, PathReadAction,
        PathWriteAction, PathWriteLocks, RawExit, run_command, run_program,
    },
};

use super::fetch::execute_fetch;

pub(crate) struct EffectContext<'a> {
    pub approver: Approver<'a>,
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

    async fn authorize(&self, context: &EffectContext<'_>, action: &Action) -> Result<(), String> {
        let decision = tokio::select! {
            biased;
            _ = context.cancel.cancelled() => return Err("interrupted".to_owned()),
            decision = context.approver.authorize(action, context.call_entry, context.now, &context.cancel) => decision,
        };
        match decision {
            Decision::Allowed { .. } => Ok(()),
            Decision::Denied { reason } => {
                Err(t!(EFFECT_DENIED, reason = reason.as_str()).to_string())
            }
        }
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
            Primitive::Exec => self.exec(context, items).await,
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
        let full_name = extension_config_key_name(&self.extension_name, &decl.name);
        let value_text = self
            .context
            .as_ref()
            .and_then(|ctx| ctx.configuration.as_ref())
            .or(self.hook_configuration.as_ref())
            .and_then(|shared| shared.get().resolved_text(&full_name).map(str::to_owned))
            .or_else(|| decl.default.clone());
        Ok(match value_text {
            Some(text) => parse_config_json(&decl.value_type, &text),
            None => Json::Null,
        })
    }

    async fn mcp(&self, context: &EffectContext<'_>, items: &[Json]) -> Result<Json, String> {
        let manager = context
            .mcp_manager
            .as_ref()
            .ok_or_else(|| t!(EFFECT_UNAVAILABLE, name = "mcp").to_string())?;
        let spec = items
            .first()
            .ok_or_else(|| t!(EFFECT_UNAVAILABLE, name = "mcp").to_string())?;
        let max_sub_calls = context
            .configuration
            .as_ref()
            .and_then(|shared| {
                let key = extension_config_key_name(&self.extension_name, "max_sub_calls");
                shared
                    .get()
                    .resolved_text(&key)
                    .and_then(|text| text.trim().parse::<usize>().ok())
            })
            .map_or(crate::mcp::DEFAULT_MAX_SUB_CALLS, |limit| {
                limit.clamp(1, crate::mcp::MAX_SUB_CALLS_LIMIT)
            });
        let trust = crate::mcp::default_trust_decider();
        let mcp_ctx = crate::mcp::McpCallContext {
            approver: context.approver,
            trust: trust.as_ref(),
            call_entry: context.call_entry,
            now: context.now,
            cancel: &context.cancel,
            default_idle_timeout: context.configuration.as_ref().map_or(
                Duration::from_secs(crate::mcp::DEFAULT_IDLE_TIMEOUT_SECS),
                crate::mcp::configured_idle_timeout,
            ),
        };
        Box::pin(manager.dispatch_primitive(spec, max_sub_calls, &mcp_ctx)).await
    }

    async fn exec(&self, context: &EffectContext<'_>, items: &[Json]) -> Result<Json, String> {
        let spool_path = crate::project_state::session_output_file(
            &context.workspace_root,
            &context.session_id,
            &format!("ext-exec-{}.log", context.call_entry.0),
        );
        let interrupt = Arc::clone(&context.interrupt);
        let progress = context.progress.clone();
        let run = match items.first() {
            Some(Json::String(command)) => {
                let action = Action::Command(CommandAction {
                    command: command.clone(),
                    working_directory: context.workspace_root.clone(),
                    location: ExecutionLocation::Host,
                });
                self.authorize(context, &action).await?;
                let command = command.clone();
                let working_directory = context.workspace_root.clone();
                tokio::task::spawn_blocking(move || {
                    run_command(crate::tools::RunCommandSpec {
                        command: &command,
                        working_directory: &working_directory,
                        timeout: Duration::from_secs(DEFAULT_TIMEOUT_SECONDS),
                        interrupt: &interrupt,
                        spool_path: &spool_path,
                        limits: DEFAULT_OUTPUT_LIMITS,
                        environment: CommandEnvironment::Minimal,
                        progress: Arc::new(move |tail: &str| progress.progress(tail)),
                    })
                })
                .await
                .map_err(|error| {
                    t!(EFFECT_FAILED, name = "exec", detail = error.to_string()).to_string()
                })?
            }
            Some(Json::Object(spec)) => {
                let (program, args, timeout_secs, working_directory) =
                    parse_program_spec(spec, &context.workspace_root)?;
                let action = Action::Command(CommandAction {
                    command: display_argv(&program, &args),
                    working_directory: working_directory.clone(),
                    location: ExecutionLocation::Host,
                });
                self.authorize(context, &action).await?;
                tokio::task::spawn_blocking(move || {
                    run_program(crate::tools::RunProgramSpec {
                        program: &program,
                        args: &args,
                        working_directory: &working_directory,
                        timeout: Duration::from_secs(timeout_secs),
                        interrupt: &interrupt,
                        spool_path: &spool_path,
                        limits: DEFAULT_OUTPUT_LIMITS,
                        environment: CommandEnvironment::Minimal,
                        progress: Arc::new(move |tail: &str| progress.progress(tail)),
                    })
                })
                .await
                .map_err(|error| {
                    t!(EFFECT_FAILED, name = "exec", detail = error.to_string()).to_string()
                })?
            }
            _ => {
                return Err(t!(crate::extensions::strings::EFFECT_EXEC_TYPE).to_string());
            }
        };
        let exit_code = match run.exit {
            RawExit::Exited { code } => code,
            _ => -1,
        };
        let output = String::from_utf8_lossy(run.tail.window()).into_owned();
        Ok(json!({"exit_code": exit_code, "output": output}))
    }

    async fn read_file(&self, context: &EffectContext<'_>, items: &[Json]) -> Result<Json, String> {
        let path = resolve_path(&context.workspace_root, items)?;
        let action = Action::PathRead(PathReadAction {
            path: path.clone(),
            location: ExecutionLocation::Host,
        });
        self.authorize(context, &action).await?;
        let file = fs::File::open(&path).map_err(|error| {
            t!(
                EFFECT_FAILED,
                name = "read-file",
                detail = error.to_string()
            )
            .to_string()
        })?;
        let mut content = String::new();
        file.take(DEFAULT_OUTPUT_LIMITS.max_bytes)
            .read_to_string(&mut content)
            .map_err(|error| {
                t!(
                    EFFECT_FAILED,
                    name = "read-file",
                    detail = error.to_string()
                )
                .to_string()
            })?;
        Ok(Json::String(content))
    }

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
        let action = Action::PathWrite(PathWriteAction {
            path: path.clone(),
            location: ExecutionLocation::Host,
        });
        self.authorize(context, &action).await?;
        let _guard = context.write_locks.lock(&path).await;
        crate::project_state::write_atomic(&path, content.as_bytes()).map_err(|error| {
            t!(
                EFFECT_FAILED,
                name = "write-file",
                detail = error.to_string()
            )
            .to_string()
        })?;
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

fn parse_program_spec(
    spec: &serde_json::Map<String, Json>,
    workspace_root: &Path,
) -> Result<(String, Vec<String>, u64, PathBuf), String> {
    let program = spec
        .get("program")
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| t!(crate::extensions::strings::EFFECT_EXEC_TYPE).to_string())?
        .to_owned();
    let args: Vec<String> = match spec.get("args") {
        None | Some(Json::Null) => Vec::new(),
        Some(Json::Array(list)) => list
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| t!(crate::extensions::strings::EFFECT_EXEC_TYPE).to_string())
            })
            .collect::<Result<Vec<_>, _>>()?,
        Some(_) => return Err(t!(crate::extensions::strings::EFFECT_EXEC_TYPE).to_string()),
    };
    let timeout_secs = spec
        .get("timeout_secs")
        .or_else(|| spec.get("timeout_seconds"))
        .and_then(Json::as_u64)
        .map_or(DEFAULT_TIMEOUT_SECONDS, |secs| secs.clamp(1, 120));
    let working_directory = spec
        .get("cwd")
        .and_then(Json::as_str)
        .map(PathBuf::from)
        .map_or_else(
            || workspace_root.to_path_buf(),
            |path| {
                if path.is_absolute() {
                    path
                } else {
                    workspace_root.join(path)
                }
            },
        );
    Ok((program, args, timeout_secs, working_directory))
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

fn display_argv(program: &str, args: &[String]) -> String {
    let mut parts = Vec::with_capacity(args.len() + 1);
    parts.push(quote_display_token(program));
    for arg in args {
        parts.push(quote_display_token(arg));
    }
    parts.join(" ")
}

fn quote_display_token(token: &str) -> String {
    if !token.is_empty()
        && token.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(byte, b'-' | b'_' | b'.' | b'/' | b':' | b'=' | b'@')
        })
    {
        return token.to_owned();
    }
    format!("'{}'", token.replace('\'', "'\"'\"'"))
}
