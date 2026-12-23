use std::{
    io::{self, BufRead, Write},
    sync::{Arc, atomic::AtomicBool},
};

use lh_core::bootstrap;
use lh_core::api::extensions::FailClosedTrust;
use lh_core::api::models::ProviderDeclaration;

use rust_i18n::t;

use crate::{engine::now_ms, ext::ensure_auto_installed, paths};

use super::strings::{
    CLI_API_KEY_EMPTY, CLI_API_KEY_PROMPT, CLI_AVAILABLE_HEADING, CLI_CANCELLED, CLI_ERROR,
    CLI_NO_PROVIDERS, CLI_NO_STDIN, CLI_OPEN_URL, CLI_SAVED, CLI_SELECT_PROMPT, CLI_SIGNED_IN,
    CLI_UNKNOWN_PROVIDER, CLI_UNKNOWN_PROVIDER_AVAILABLE,
};

use super::store::{begin_subscription, complete_subscription, saved_tokens, store_api_key};

pub async fn run_cli_login(provider_filter: Option<&str>) -> i32 {
    let home = paths::home();
    let home_for_sync = home.clone();
    let _ = tokio::task::spawn_blocking(move || ensure_auto_installed(&home_for_sync)).await;

    let cwd = match std::env::current_dir() {
        Ok(dir) => dir,
        Err(error) => {
            eprintln!("{}", t!(CLI_ERROR, error = error.to_string()));
            return 1;
        }
    };
    let workspace_root = lh_core::api::project_state::resolve_workspace_root(&cwd).unwrap_or(cwd);
    let runtime = match bootstrap::WorkspaceRuntime::open(bootstrap::WorkspaceRuntimeConfig {
        workspace_root,
        home,
        explicit_extensions: &[],
        frontend_keys: Vec::new(),
        trust: &FailClosedTrust,
        interrupt: Arc::new(AtomicBool::new(false)),
        now: now_ms(),
    })
    .await
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("{}", t!(CLI_ERROR, error = error.to_string()));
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
        eprintln!("{}", t!(CLI_ERROR, error = t!(CLI_NO_PROVIDERS).as_ref()));
        runtime.close_extensions().await;
        return 1;
    }

    let selected = match select_provider(&providers, provider_filter) {
        Ok(provider) => provider,
        Err(message) => {
            eprintln!("{}", t!(CLI_ERROR, error = message.as_str()));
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
    println!("{}", t!(CLI_AVAILABLE_HEADING));
    for (index, decl) in providers.iter().enumerate() {
        println!("  {}. {} ({})", index + 1, decl.id, decl.auth.method_name());
    }
    let choice = prompt_line(t!(CLI_SELECT_PROMPT).as_ref())?;
    let trimmed = choice.trim();
    if trimmed.is_empty() {
        return Err(t!(CLI_CANCELLED).to_string());
    }
    if let Ok(number) = trimmed.parse::<usize>()
        && number >= 1
        && number <= providers.len()
    {
        return Ok(providers[number - 1].clone());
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
    let prompt = t!(CLI_API_KEY_PROMPT, provider = declaration.id.as_str()).to_string();
    let line = match prompt_line(&prompt) {
        Ok(line) => line,
        Err(message) => {
            eprintln!("{}", t!(CLI_ERROR, error = message.as_str()));
            return 1;
        }
    };
    let key = line.trim();
    if key.is_empty() {
        eprintln!("{}", t!(CLI_ERROR, error = t!(CLI_API_KEY_EMPTY).as_ref()));
        return 1;
    }
    match store_api_key(runtime.credentials(), &declaration.id, key, now_ms()).await {
        Ok(()) => {
            println!("{}", t!(CLI_SAVED, provider = declaration.id.as_str()));
            0
        }
        Err(error) => {
            eprintln!("{}", t!(CLI_ERROR, error = error.to_string()));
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
            eprintln!("{}", t!(CLI_ERROR, error = error.to_string()));
            return 1;
        }
    };
    println!("{}", t!(CLI_OPEN_URL));
    println!("  {}", attempt.authorize_url);
    match complete_subscription(runtime.openai_login(), attempt, &declaration.id, now_ms()).await {
        Ok(()) => {
            println!("{}", t!(CLI_SIGNED_IN, provider = declaration.id.as_str()));
            0
        }
        Err(error) => {
            eprintln!("{}", t!(CLI_ERROR, error = error.to_string()));
            1
        }
    }
}

fn prompt_line(prompt: &str) -> Result<String, String> {
    print!("{prompt}");
    io::stdout().flush().map_err(|error| error.to_string())?;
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
