use std::{
    io::{self, BufRead, Write},
    sync::{Arc, atomic::AtomicBool},
};

use lh_core::{FailClosedTrust, ProviderDeclaration, bootstrap};

use crate::{engine::now_ms, ext::ensure_auto_installed, paths};

use super::store::{begin_subscription, complete_subscription, saved_tokens, store_api_key};

pub async fn run_cli_login(provider_filter: Option<&str>) -> i32 {
    let home = paths::home();
    let home_for_sync = home.clone();
    let _ = tokio::task::spawn_blocking(move || ensure_auto_installed(&home_for_sync)).await;

    let cwd = match std::env::current_dir() {
        Ok(dir) => dir,
        Err(error) => {
            eprintln!("lh login: {error}");
            return 1;
        }
    };
    let workspace_root = lh_core::resolve_workspace_root(&cwd).unwrap_or(cwd);
    let runtime = match bootstrap::WorkspaceRuntime::open(
        workspace_root,
        home,
        &[],
        Vec::new(),
        &FailClosedTrust,
        Arc::new(AtomicBool::new(false)),
        now_ms(),
    )
    .await
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("lh login: {error}");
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
        eprintln!("lh login: no authenticating providers are installed");
        runtime.close_extensions().await;
        return 1;
    }

    let selected = match select_provider(&providers, provider_filter) {
        Ok(provider) => provider,
        Err(message) => {
            eprintln!("lh login: {message}");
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
                format!(
                    "unknown provider `{wanted}` (available: {})",
                    ids.join(", ")
                )
            });
    }
    println!("Available providers:");
    for (index, decl) in providers.iter().enumerate() {
        println!(
            "  {}. {} ({})",
            index + 1,
            decl.id,
            decl.auth.method_name()
        );
    }
    let choice = prompt_line("Select provider (number or id): ")?;
    let trimmed = choice.trim();
    if trimmed.is_empty() {
        return Err("login cancelled".to_owned());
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
        .ok_or_else(|| format!("unknown provider `{trimmed}`"))
}

async fn run_api_key_login(
    runtime: &bootstrap::WorkspaceRuntime,
    declaration: &ProviderDeclaration,
) -> i32 {
    let prompt = format!("Enter API key for {}: ", declaration.id);
    let line = match prompt_line(&prompt) {
        Ok(line) => line,
        Err(message) => {
            eprintln!("lh login: {message}");
            return 1;
        }
    };
    let key = line.trim();
    if key.is_empty() {
        eprintln!("lh login: API key must not be empty");
        return 1;
    }
    match store_api_key(runtime.credentials(), &declaration.id, key, now_ms()).await {
        Ok(()) => {
            println!("Saved credentials for {}.", declaration.id);
            0
        }
        Err(error) => {
            eprintln!("lh login: {error}");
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
            eprintln!("lh login: {error}");
            return 1;
        }
    };
    println!("Open the following URL in your browser to sign in:");
    println!("  {}", attempt.authorize_url);
    match complete_subscription(runtime.openai_login(), attempt, &declaration.id, now_ms()).await {
        Ok(()) => {
            println!("Signed in to {}.", declaration.id);
            0
        }
        Err(error) => {
            eprintln!("lh login: {error}");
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
        return Err("no input received on stdin".to_owned());
    }
    Ok(line)
}
