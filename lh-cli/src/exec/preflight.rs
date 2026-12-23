use std::{
    io::{IsTerminal, Read},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use lh_core::bootstrap;
use lh_core::api::extensions::FailClosedTrust;
use lh_core::api::models::{Credential, CredentialStore, ModelKey, ModelReference, Provider, ThinkingKey, resolve_credential};
use lh_core::api::session::{SessionCapabilities, SessionRunner};
use lh_core::api::storage::SessionId;
use lh_core::api::tools::{ApplyModelKey, ModelReviewer, ReviewerEffortKey, ReviewerModelKey, ToolRegistry};
use rust_i18n::t;

use crate::{engine::now_ms, ext::ensure_auto_installed, paths, strings};

use super::{
    args::ExecOptions, deciders::HeadlessAnswerer, error::ExecFailure, events::HeadlessEventSink,
};

static SESSION_COUNTER: AtomicU64 = AtomicU64::new(0);

pub(super) struct PreparedExec {
    pub prompt: String,
    pub session_id: SessionId,
    pub model: String,
    pub secrets: Arc<Vec<String>>,
    pub answerer: Arc<HeadlessAnswerer>,
    pub events: Arc<HeadlessEventSink>,
    pub runtime: bootstrap::WorkspaceRuntime,
    pub runner: SessionRunner,
}

pub(super) async fn prepare(options: &ExecOptions) -> Result<PreparedExec, ExecFailure> {
    let prompt = resolve_prompt(options.prompt.clone()).await?;
    let start = std::env::current_dir().map_err(|error| ExecFailure::invalid(error.to_string()))?;
    let workspace_root = lh_core::api::project_state::resolve_workspace_root(&start)
        .map_err(|error| ExecFailure::invalid(error.to_string()))?;
    if !workspace_root.is_dir() {
        return Err(ExecFailure::invalid(
            t!(
                strings::EXEC_WORKSPACE_NOT_DIRECTORY,
                path = workspace_root.display().to_string()
            )
            .to_string(),
        ));
    }
    lh_core::api::project_state::ensure_state_tree(&workspace_root)
        .map_err(|error| ExecFailure::invalid(error.to_string()))?;

    let home = paths::home();
    let home_for_sync = home.clone();
    let _ = tokio::task::spawn_blocking(move || ensure_auto_installed(&home_for_sync)).await;

    let runtime = bootstrap::WorkspaceRuntime::open(bootstrap::WorkspaceRuntimeConfig {
        workspace_root: workspace_root.clone(),
        home: home.clone(),
        explicit_extensions: &options.explicit_extensions,
        frontend_keys: Vec::new(),
        trust: &FailClosedTrust,
        interrupt: Arc::new(AtomicBool::new(false)),
        now: now_ms(),
    })
    .await
    .map_err(|error| ExecFailure::invalid(error.to_string()))?;

    let configuration = runtime.shared_configuration().get();
    let gc_root = workspace_root.clone();
    let gc_home = home.clone();
    let gc_policy = lh_core::api::storage::resolve_storage_policy(&configuration);
    tokio::spawn(async move {
        let _ = lh_core::api::storage::maybe_run_throttled_gc(
            &gc_root,
            &gc_home,
            gc_policy,
            now_ms(),
        )
        .await;
    });
    let model = options
        .model
        .clone()
        .or_else(|| {
            ModelKey::resolve(&configuration).map(|reference| reference.as_str().to_owned())
        })
        .ok_or_else(|| ExecFailure::invalid(t!(strings::EXEC_MISSING_MODEL).to_string()))?;
    let reference = ModelReference::parse(&model).ok_or_else(|| {
        ExecFailure::invalid(t!(strings::EXEC_INVALID_MODEL).to_string()).with_model(&model)
    })?;

    let (declaration, _) = runtime
        .providers()
        .resolve_model(&reference)
        .map_err(|error| ExecFailure::invalid(error.to_string()).with_model(&model))?;

    let mut secret_list = Vec::new();
    preflight_credential(declaration, runtime.credentials(), &mut secret_list)
        .await
        .map_err(|message| {
            ExecFailure::invalid(message)
                .with_model(&model)
                .with_secrets(secret_list.clone())
        })?;

    let session_id = resolve_target_session(&workspace_root, options.session.as_deref())
        .await
        .map_err(|message| {
            ExecFailure::invalid(message)
                .with_session(options.session.clone().unwrap_or_default())
                .with_model(&model)
                .with_secrets(secret_list.clone())
        })?;

    let secrets = Arc::new(secret_list);
    let provider = runtime
        .provider_factory()
        .resolve(&reference)
        .map_err(|error| {
            ExecFailure::invalid(error.to_string())
                .with_session(session_id.as_str())
                .with_model(&model)
                .with_secrets((*secrets).clone())
        })?
        .provider;

    let reviewer_reference =
        ReviewerModelKey::resolve(&configuration).unwrap_or_else(|| reference.clone());
    let reviewer_provider = if reviewer_reference == reference {
        Arc::clone(&provider)
    } else {
        runtime
            .provider_factory()
            .resolve(&reviewer_reference)
            .map_err(|error| {
                ExecFailure::invalid(error.to_string())
                    .with_session(session_id.as_str())
                    .with_model(&model)
                    .with_secrets((*secrets).clone())
            })?
            .provider
    };
    let reviewer = Arc::new(ModelReviewer::new(
        reviewer_provider,
        reviewer_reference.as_str(),
        ReviewerEffortKey::resolve(&configuration).as_f64(),
    ));

    let (apply_provider, apply_model) = match ApplyModelKey::resolve(&configuration) {
        Some(apply_ref) => {
            let built: Arc<dyn Provider> = runtime
                .provider_factory()
                .resolve(&apply_ref)
                .map_err(|error| {
                    ExecFailure::invalid(error.to_string())
                        .with_session(session_id.as_str())
                        .with_model(&model)
                        .with_secrets((*secrets).clone())
                })?
                .provider;
            (Some(built), Some(apply_ref.as_str().to_owned()))
        }
        None => (None, None),
    };

    let answerer = Arc::new(HeadlessAnswerer::new(Arc::clone(&secrets)));
    let events = Arc::new(HeadlessEventSink::new(
        options.output,
        options.quiet,
        Arc::clone(&secrets),
    ));

    let capabilities = SessionCapabilities {
        provider,
        reviewer,
        answerer: Arc::clone(&answerer) as Arc<dyn lh_core::api::tools::Answerer>,
        asker: Arc::new(lh_core::api::tools::UnavailableAsker),
        tools: ToolRegistry::new(),
        extensions: Some(lh_core::api::session::ExtensionRequest {
            home,
            explicit_paths: options.explicit_extensions.clone(),
            trust: Arc::new(FailClosedTrust),
        }),
        current_dir: Some(start),
        events: Arc::clone(&events) as Arc<dyn lh_core::api::session::EventSink>,
        model: model.clone(),
        thinking: ThinkingKey::resolve(&configuration).as_f64(),
        configuration: runtime.shared_configuration(),
        catalog: runtime.catalog_store().clone(),
        apply_provider,
        apply_model,
        provider_factory: Some(runtime.provider_factory().clone()),
    };

    let runner = runtime
        .open_headless_runner(&session_id, capabilities, options.allow_mutations, now_ms())
        .await
        .map_err(|error| {
            ExecFailure::failed(error.to_string())
                .with_session(session_id.as_str())
                .with_model(&model)
                .with_secrets((*secrets).clone())
        })?;

    Ok(PreparedExec {
        prompt,
        session_id,
        model,
        secrets,
        answerer,
        events,
        runtime,
        runner,
    })
}

async fn resolve_prompt(arg_prompt: Option<String>) -> Result<String, ExecFailure> {
    let piped_text = tokio::task::spawn_blocking(|| -> Result<Option<String>, String> {
        let stdin = std::io::stdin();
        if stdin.is_terminal() {
            return Ok(None);
        }
        let mut buffer = String::new();
        stdin
            .lock()
            .read_to_string(&mut buffer)
            .map_err(|error| error.to_string())?;
        if buffer.trim().is_empty() {
            Ok(None)
        } else {
            Ok(Some(buffer))
        }
    })
    .await
    .map_err(|error| ExecFailure::invalid(error.to_string()))?
    .map_err(ExecFailure::invalid)?;

    match (arg_prompt, piped_text) {
        (Some(arg), Some(piped)) => {
            if arg.trim().is_empty() {
                Ok(piped)
            } else {
                Ok(format!("{arg}\n\n<stdin>\n{piped}\n</stdin>"))
            }
        }
        (None, None) => Err(ExecFailure::invalid(
            t!(strings::EXEC_PROMPT_MISSING).to_string(),
        )),
        (Some(arg), None) => {
            if arg.trim().is_empty() {
                Err(ExecFailure::invalid(
                    t!(strings::EXEC_PROMPT_MISSING).to_string(),
                ))
            } else {
                Ok(arg)
            }
        }
        (None, Some(piped)) => Ok(piped),
    }
}

async fn resolve_target_session(
    workspace_root: &Path,
    session_arg: Option<&str>,
) -> Result<SessionId, String> {
    match session_arg {
        Some(raw) => {
            let id = SessionId::new(raw).map_err(|error| error.to_string())?;
            let existing = bootstrap::open_read_only_existing_session(workspace_root, &id)
                .await
                .map_err(|error| error.to_string())?;
            let Some(ro) = existing else {
                return Err(t!(strings::EXEC_SESSION_NOT_FOUND, id = raw).to_string());
            };
            let metadata = ro.metadata().await.map_err(|error| error.to_string())?;
            if metadata.parent.is_some() {
                return Err(t!(strings::EXEC_CHILD_SESSION_REJECTED, id = raw).to_string());
            }
            Ok(id)
        }
        None => {
            let seq = SESSION_COUNTER.fetch_add(1, Ordering::Relaxed);
            let id = format!("s-{}-{seq}", now_ms().0);
            SessionId::new(id).map_err(|error| error.to_string())
        }
    }
}

async fn preflight_credential(
    declaration: &lh_core::api::models::ProviderDeclaration,
    credentials: &CredentialStore,
    secret_list: &mut Vec<String>,
) -> Result<(), String> {
    if declaration.auth.is_none() {
        return Ok(());
    }
    let stored = credentials
        .get(&declaration.id, declaration.auth.method_name())
        .await
        .map_err(|error| error.to_string())?;
    let env_name = declaration.auth.env_var_name(&declaration.id);
    let env = env_name
        .as_deref()
        .and_then(|name| std::env::var(name).ok());
    if let Some(ref val) = env
        && !val.trim().is_empty()
    {
        secret_list.push(val.clone());
    }
    let credential = resolve_credential(&declaration.auth, stored, env).ok_or_else(|| {
        let base = t!(
            strings::EXEC_MISSING_CREDENTIAL,
            provider = declaration.id.as_str()
        )
        .to_string();
        match env_name {
            Some(var) => t!(
                strings::EXEC_MISSING_CREDENTIAL_WITH_ENV,
                base = base.as_str(),
                var = var
            )
            .to_string(),
            None => base,
        }
    })?;
    match credential {
        Credential::ApiKey { api_key } => secret_list.push(api_key.expose().to_owned()),
        Credential::Login(tokens) => {
            secret_list.push(tokens.access_token.expose().to_owned());
            secret_list.push(tokens.refresh_token.expose().to_owned());
        }
        Credential::None => {}
    }
    Ok(())
}
