//! The host effect dispatcher: performs a declared primitive for a VM request,
//! passing mutations through the approval gate. Effects need a tool-call audit
//! entry, so a hook context (no entry) fails closed.

use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};

use rust_i18n::t;

use crate::session_events::ToolProgress;
use crate::{
    entry_tree::EntryOrdinal,
    extensions::{
        manifest::Primitive,
        scheme::{EffectHandler, sexpr::Sexpr},
        strings::{
            EFFECT_DENIED, EFFECT_FAILED, EFFECT_UNAVAILABLE, EFFECT_UNDECLARED,
            FETCH_UNIMPLEMENTED,
        },
    },
    store::TimestampMs,
    tools::{
        Action, Approver, CommandAction, CommandEnvironment, DEFAULT_OUTPUT_LIMITS,
        DEFAULT_TIMEOUT_SECONDS, Decision, ExecutionLocation, OutputRecorder, PathReadAction,
        PathWriteAction, PathWriteLocks, RawExit, run_command,
    },
};

/// The approval and IO capabilities an extension tool call carries. A hook
/// dispatch supplies none, so its effect requests fail closed.
pub struct EffectContext<'a> {
    pub approver: Approver<'a>,
    pub call_entry: EntryOrdinal,
    pub workspace_root: PathBuf,
    pub session_id: String,
    pub output: &'a OutputRecorder,
    pub interrupt: Arc<AtomicBool>,
    pub now: TimestampMs,
    pub progress: ToolProgress,
    pub write_locks: PathWriteLocks,
}

pub struct EffectDispatcher<'a> {
    declared: Vec<Primitive>,
    context: Option<EffectContext<'a>>,
}

impl<'a> EffectDispatcher<'a> {
    pub fn new(declared: Vec<Primitive>, context: Option<EffectContext<'a>>) -> Self {
        Self { declared, context }
    }

    async fn authorize(&self, context: &EffectContext<'_>, action: &Action) -> Result<(), String> {
        let decision = context
            .approver
            .authorize(action, context.call_entry, context.now)
            .await;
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
    async fn handle(&mut self, primitive: &str, arguments: &Sexpr) -> Result<Sexpr, String> {
        let parsed = Primitive::from_name(primitive)
            .ok_or_else(|| t!(EFFECT_UNDECLARED, name = primitive).to_string())?;
        if !self.declared.contains(&parsed) {
            return Err(t!(EFFECT_UNDECLARED, name = primitive).to_string());
        }
        if parsed == Primitive::Fetch {
            return Err(t!(FETCH_UNIMPLEMENTED).to_string());
        }
        let context = self
            .context
            .as_ref()
            .ok_or_else(|| t!(EFFECT_UNAVAILABLE, name = primitive).to_string())?;
        let items = arguments.as_list().unwrap_or(&[]);
        match parsed {
            Primitive::Exec => self.exec(context, items).await,
            Primitive::ReadFile => self.read_file(context, items).await,
            Primitive::WriteFile => self.write_file(context, items).await,
            Primitive::Log => log(items),
            Primitive::Time => Ok(Sexpr::Integer(context.now.0)),
            Primitive::Fetch => Err(t!(FETCH_UNIMPLEMENTED).to_string()),
        }
    }
}

impl EffectDispatcher<'_> {
    async fn exec(&self, context: &EffectContext<'_>, items: &[Sexpr]) -> Result<Sexpr, String> {
        let command = items
            .first()
            .and_then(Sexpr::as_str)
            .ok_or_else(|| "exec needs a command string".to_owned())?;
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
        Ok(Sexpr::List(vec![
            Sexpr::List(vec![
                Sexpr::symbol("exit-code"),
                Sexpr::Integer(exit_code as i64),
            ]),
            Sexpr::List(vec![Sexpr::symbol("output"), Sexpr::string(&output)]),
        ]))
    }

    async fn read_file(
        &self,
        context: &EffectContext<'_>,
        items: &[Sexpr],
    ) -> Result<Sexpr, String> {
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
        Ok(Sexpr::string(&content))
    }

    async fn write_file(
        &self,
        context: &EffectContext<'_>,
        items: &[Sexpr],
    ) -> Result<Sexpr, String> {
        let path = resolve_path(&context.workspace_root, items)?;
        let content = items
            .get(1)
            .and_then(Sexpr::as_str)
            .ok_or_else(|| "write-file needs content".to_owned())?;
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
        Ok(Sexpr::symbol("ok"))
    }
}

fn log(items: &[Sexpr]) -> Result<Sexpr, String> {
    let message = items
        .first()
        .and_then(Sexpr::as_str)
        .ok_or_else(|| "log needs a message".to_owned())?;
    eprintln!("[extension] {message}");
    Ok(Sexpr::symbol("ok"))
}

fn resolve_path(workspace_root: &Path, items: &[Sexpr]) -> Result<PathBuf, String> {
    let path = items
        .first()
        .and_then(Sexpr::as_str)
        .ok_or_else(|| "a file path string is required".to_owned())?;
    let path = PathBuf::from(path);
    Ok(if path.is_absolute() {
        path
    } else {
        workspace_root.join(path)
    })
}
