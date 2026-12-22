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
    session_events::ToolProgress,
    store::TimestampMs,
    tools::{
        Action, Approver, CommandAction, CommandEnvironment, DEFAULT_OUTPUT_LIMITS,
        DEFAULT_TIMEOUT_SECONDS, Decision, ExecutionLocation, OutputRecorder, PathReadAction,
        PathWriteAction, PathWriteLocks, RawExit, run_command,
    },
};

use super::fetch::execute_fetch;

pub struct EffectContext<'a> {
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
}

pub struct EffectDispatcher<'a> {
    extension_name: String,
    declared: Vec<Primitive>,
    config_keys: Vec<ConfigKeyDecl>,
    secrets: Vec<SecretDecl>,
    context: Option<EffectContext<'a>>,
    side_effect_ran: bool,
}

impl<'a> EffectDispatcher<'a> {
    pub fn new(declared: Vec<Primitive>, context: Option<EffectContext<'a>>) -> Self {
        Self {
            extension_name: String::new(),
            declared,
            config_keys: Vec::new(),
            secrets: Vec::new(),
            context,
            side_effect_ran: false,
        }
    }

    pub fn side_effect_ran(&self) -> bool {
        self.side_effect_ran
    }

    pub fn with_metadata(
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
            decision = context.approver.authorize(action, context.call_entry, context.now) => decision,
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
        let context = self
            .context
            .as_ref()
            .ok_or_else(|| t!(EFFECT_UNAVAILABLE, name = primitive).to_string())?;
        let items = arguments.as_array().map(Vec::as_slice).unwrap_or(&[]);
        let result = match parsed {
            Primitive::Exec => self.exec(context, items).await,
            Primitive::ReadFile => self.read_file(context, items).await,
            Primitive::WriteFile => self.write_file(context, items).await,
            Primitive::Log => log(items),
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
        };
        if result.is_ok()
            && matches!(
                parsed,
                Primitive::Exec | Primitive::WriteFile | Primitive::Fetch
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
            .and_then(|shared| shared.get().resolved_text(&full_name).map(str::to_owned))
            .or_else(|| decl.default.clone());
        Ok(match value_text {
            Some(text) => parse_config_json(&decl.value_type, &text),
            None => Json::Null,
        })
    }

    async fn exec(&self, context: &EffectContext<'_>, items: &[Json]) -> Result<Json, String> {
        let command = items
            .first()
            .and_then(Json::as_str)
            .ok_or_else(|| t!(crate::extensions::strings::EFFECT_EXEC_TYPE).to_string())?;
        let action = Action::Command(CommandAction {
            command: command.to_owned(),
            working_directory: context.workspace_root.clone(),
            location: ExecutionLocation::Host,
        });
        self.authorize(context, &action).await?;
        let spool_path = crate::project_state::session_output_directory(
            &context.workspace_root,
            &context.session_id,
        )
        .join(format!("ext-exec-{}.log", context.call_entry.0));
        let command = command.to_owned();
        let working_directory = context.workspace_root.clone();
        let interrupt = Arc::clone(&context.interrupt);
        let progress = context.progress.clone();
        let run = tokio::task::spawn_blocking(move || {
            run_command(
                &command,
                &working_directory,
                Duration::from_secs(DEFAULT_TIMEOUT_SECONDS),
                &interrupt,
                &spool_path,
                DEFAULT_OUTPUT_LIMITS,
                CommandEnvironment::Minimal,
                Arc::new(move |tail: &str| progress.progress(tail)),
            )
        })
        .await
        .map_err(|error| {
            t!(EFFECT_FAILED, name = "exec", detail = error.to_string()).to_string()
        })?;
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
}

fn log(items: &[Json]) -> Result<Json, String> {
    let message = items
        .first()
        .and_then(Json::as_str)
        .ok_or_else(|| t!(crate::extensions::strings::EFFECT_LOG_MESSAGE).to_string())?;
    eprintln!("[extension] {message}");
    Ok(Json::Bool(true))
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
