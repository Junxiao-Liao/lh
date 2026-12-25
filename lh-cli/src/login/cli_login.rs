use std::{
    io::{self, BufRead, Write},
    sync::{Arc, atomic::AtomicBool},
};

use lh_core::api::extensions::FailClosedTrust;
use lh_core::api::models::ProviderDeclaration;
use lh_core::bootstrap;

use rust_i18n::t;

use crate::{engine::now_ms, ext::ensure_auto_installed, paths, terminal::read_secret};

use super::strings::{
    CLI_API_KEY_EMPTY, CLI_API_KEY_PROMPT, CLI_AVAILABLE_HEADING, CLI_CANCELLED, CLI_ERROR,
    CLI_NO_PROVIDERS, CLI_NO_STDIN, CLI_OPEN_URL, CLI_SAVED, CLI_SELECT_PROMPT, CLI_SIGNED_IN,
    CLI_UNKNOWN_PROVIDER, CLI_UNKNOWN_PROVIDER_AVAILABLE,
};

use super::store::{begin_subscription, complete_subscription, saved_tokens, store_api_key};

fn write_stdout(message: impl std::fmt::Display) {
    let _ = writeln!(io::stdout().lock(), "{message}");
}

fn write_stderr(message: impl std::fmt::Display) {
    let _ = writeln!(io::stderr().lock(), "{message}");
}

pub async fn run_cli_login(provider_filter: Option<&str>) -> i32 {
    let home = paths::home();
    let home_for_sync = home.clone();
    let _ = tokio::task::spawn_blocking(move || ensure_auto_installed(&home_for_sync)).await;

    let cwd = match std::env::current_dir() {
        Ok(dir) => dir,
        Err(error) => {
            write_stderr(t!(CLI_ERROR, error = error.to_string()));
            return 1;
        }
    };
    let workspace_root = lh_core::api::project_state::resolve_workspace_root(&cwd).unwrap_or(cwd);
    let runtime = match bootstrap::WorkspaceRuntime::open(bootstrap::WorkspaceRuntimeConfig {
        workspace_root,
        home,
        explicit_extensions: &[],
        frontend_keys: crate::startup::frontend_config_keys(),
        trust: &FailClosedTrust,
        interrupt: Arc::new(AtomicBool::new(false)),
        now: now_ms(),
    })
    .await
    {
        Ok(runtime) => runtime,
        Err(error) => {
            write_stderr(t!(CLI_ERROR, error = error.to_string()));
            return 1;
        }
    };

    let mut providers: Vec<ProviderDeclaration> = runtime
        .providers()
        .declarations()
        .filter(|decl| !decl.auth.is_none())
        .cloned()
        .collect();
    providers.sort_by(|left, right| left.id.cmp(&right.id));
    if providers.is_empty() {
        write_stderr(t!(CLI_ERROR, error = t!(CLI_NO_PROVIDERS).as_ref()));
        runtime.close_extensions().await;
        return 1;
    }

    let selected = match select_provider(&providers, provider_filter) {
        Ok(provider) => provider,
        Err(message) => {
            write_stderr(t!(CLI_ERROR, error = message.as_str()));
            runtime.close_extensions().await;
            return 1;
        }
    };

    let exit_code = match selected.auth.method_name() {
        "login" => run_subscription_login(&runtime, &selected).await,
        _ => run_api_key_login(&runtime, &selected).await,
    };
    runtime.close_extensions().await;
    exit_code
}

fn select_provider(
    providers: &[ProviderDeclaration],
    filter: Option<&str>,
) -> Result<ProviderDeclaration, String> {
    if let Some(wanted) = filter {
        return providers
            .iter()
            .find(|decl| decl.id.eq_ignore_ascii_case(wanted))
            .cloned()
            .ok_or_else(|| {
                let ids: Vec<&str> = providers.iter().map(|decl| decl.id.as_str()).collect();
                t!(
                    CLI_UNKNOWN_PROVIDER_AVAILABLE,
                    name = wanted,
                    available = ids.join(", ").as_str()
                )
                .to_string()
            });
    }
    write_stdout(t!(CLI_AVAILABLE_HEADING));
    for (index, decl) in providers.iter().enumerate() {
        write_stdout(format_args!(
            "  {}. {} ({})",
            index + 1,
            decl.id,
            decl.auth.method_name()
        ));
    }
    let choice = prompt_line(t!(CLI_SELECT_PROMPT).as_ref())?;
    let trimmed = choice.trim();
    if trimmed.is_empty() {
        return Err(t!(CLI_CANCELLED).to_string());
    }
    if let Ok(number) = trimmed.parse::<usize>()
        && number >= 1
        && let Some(provider) = providers.get(number - 1)
    {
        return Ok(provider.clone());
    }
    providers
        .iter()
        .find(|decl| decl.id.eq_ignore_ascii_case(trimmed))
        .cloned()
        .ok_or_else(|| t!(CLI_UNKNOWN_PROVIDER, name = trimmed).to_string())
}

async fn run_api_key_login(
    runtime: &bootstrap::WorkspaceRuntime,
    declaration: &ProviderDeclaration,
) -> i32 {
    let prompt = t!(CLI_API_KEY_PROMPT, provider = declaration.id.as_str());
    let entered = read_secret(&prompt)
        .map_err(|error| error.to_string())
        .and_then(|line| line.ok_or_else(|| t!(CLI_CANCELLED).to_string()));
    let line = match entered {
        Ok(line) => line,
        Err(message) => {
            write_stderr(t!(CLI_ERROR, error = message.as_str()));
            return 1;
        }
    };
    let key = line.trim();
    if key.is_empty() {
        write_stderr(t!(CLI_ERROR, error = t!(CLI_API_KEY_EMPTY).as_ref()));
        return 1;
    }
    match store_api_key(runtime.credentials(), &declaration.id, key, now_ms()).await {
        Ok(()) => {
            write_stdout(t!(CLI_SAVED, provider = declaration.id.as_str()));
            0
        }
        Err(error) => {
            write_stderr(t!(CLI_ERROR, error = error));
            1
        }
    }
}

async fn run_subscription_login(
    runtime: &bootstrap::WorkspaceRuntime,
    declaration: &ProviderDeclaration,
) -> i32 {
    let saved = saved_tokens(
        runtime.credentials(),
        &declaration.id,
        declaration.auth.method_name(),
    )
    .await;
    let attempt = match begin_subscription(runtime.openai_login(), saved.as_ref()).await {
        Ok(attempt) => attempt,
        Err(error) => {
            write_stderr(t!(CLI_ERROR, error = error));
            return 1;
        }
    };
    write_stdout(t!(CLI_OPEN_URL));
    write_stdout(format_args!("  {}", attempt.authorize_url));
    match complete_subscription(runtime.openai_login(), attempt, &declaration.id, now_ms()).await {
        Ok(()) => {
            write_stdout(t!(CLI_SIGNED_IN, provider = declaration.id.as_str()));
            0
        }
        Err(error) => {
            write_stderr(t!(CLI_ERROR, error = error));
            1
        }
    }
}

fn prompt_line(prompt: &str) -> Result<String, String> {
    let mut stdout = io::stdout().lock();
    write!(stdout, "{prompt}").map_err(|error| error.to_string())?;
    stdout.flush().map_err(|error| error.to_string())?;
    let mut line = String::new();
    let bytes = io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|error| error.to_string())?;
    if bytes == 0 {
        return Err(t!(CLI_NO_STDIN).to_string());
    }
    Ok(line)
}
