use lh_core::{EntryKind, MessageEntry, ToolCall, ToolResult};

use super::state::{AppState, EngineMessage, TreeEntry};
use crate::{
    config::{self, KeyRow},
    engine::now_ms,
    login, models, sessions,
    startup::Handles,
    theme,
    transcript::{Block, ToolStatus},
};

const PAGE_SIZE: std::num::NonZeroU16 = match std::num::NonZeroU16::new(200) {
    Some(value) => value,
    None => std::num::NonZeroU16::MIN,
};

pub fn spawn_load_models(handles: &Handles, provider_filter: Option<String>) {
    let fetcher = handles.catalog.clone();
    let providers = handles.providers.clone();
    let credentials = handles.credentials.clone();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let loaded = models::load_all_models(
            &fetcher,
            &providers,
            &credentials,
            provider_filter.as_deref(),
            now_ms(),
        )
        .await;
        let _ = tx.send(EngineMessage::ModelsLoaded(loaded));
    });
}

pub fn spawn_load_sessions(handles: &Handles) {
    let workspace_root = handles.workspace_root.clone();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let listings = sessions::load(&workspace_root).await;
        let _ = tx.send(EngineMessage::SessionsLoaded(listings));
    });
}

pub fn spawn_load_config(handles: &Handles, state: &AppState) {
    let keys = config_keys(handles);
    let project_grants = handles.project_grants.clone();
    let project_trust = handles.project_trust.clone();
    let session_grants = state
        .tabs
        .active_id()
        .and_then(|id| handles.bridges.get(id))
        .map(|bridge| bridge.runner().session_grants());
    #[cfg(feature = "bundled")]
    let active_runner = state
        .tabs
        .active_id()
        .and_then(|id| handles.bridges.get(id))
        .map(|bridge| std::sync::Arc::clone(bridge.runner()));
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let grants = match session_grants {
            Some(session_grants) => {
                config::load_grants(&project_grants, &project_trust, &session_grants).await
            }
            None => config::load_project_grants(&project_grants, &project_trust).await,
        };
        #[cfg(feature = "bundled")]
        let sandbox_range = match active_runner {
            Some(runner) => Some(runner.sandbox_range().await.full_lines()),
            None => None,
        };
        #[cfg(not(feature = "bundled"))]
        let sandbox_range = None;
        let _ = tx.send(EngineMessage::ConfigLoaded {
            keys,
            grants,
            sandbox_range,
        });
    });
}

pub fn spawn_load_files(handles: &Handles, prefix: String) {
    let workspace_root = handles.workspace_root.clone();
    let tx = handles.engine_tx.clone();
    tokio::task::spawn_blocking(move || {
        let files = crate::composer::complete_files(&workspace_root, &prefix, 100);
        let _ = tx.send(EngineMessage::FilesLoaded(files));
    });
}

pub fn spawn_load_tree(handles: &Handles, session: String) {
    let runner = handles
        .bridges
        .get(&session)
        .map(|bridge| std::sync::Arc::clone(bridge.runner()));
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let entries = match runner {
            Some(runner) => load_tree_entries(&runner).await,
            None => Vec::new(),
        };
        let _ = tx.send(EngineMessage::TreeLoaded { session, entries });
    });
}

pub fn spawn_reload_history(handles: &Handles, session: String) {
    let runner = handles
        .bridges
        .get(&session)
        .map(|bridge| std::sync::Arc::clone(bridge.runner()));
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let blocks = match runner {
            Some(runner) => load_history_blocks(&runner).await,
            None => Vec::new(),
        };
        let _ = tx.send(EngineMessage::HistoryLoaded { session, blocks });
    });
}

pub fn spawn_load_plan(handles: &Handles, session: String) {
    let runner = handles
        .bridges
        .get(&session)
        .map(|bridge| std::sync::Arc::clone(bridge.runner()));
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let entries = match runner {
            Some(runner) => runner.plan().await.unwrap_or_default(),
            None => Vec::new(),
        };
        let _ = tx.send(EngineMessage::PlanLoaded { session, entries });
    });
}

pub fn spawn_load_context(handles: &Handles, session: String) {
    let runner = handles
        .bridges
        .get(&session)
        .map(|bridge| std::sync::Arc::clone(bridge.runner()));
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let report = match runner {
            Some(runner) => runner
                .context_report()
                .await
                .map_err(|error| error.to_string()),
            None => Err("no active session yet; send a message first".to_owned()),
        };
        let _ = tx.send(EngineMessage::ContextLoaded { session, report });
    });
}

pub fn spawn_request_compaction(
    handles: &Handles,
    session: String,
    instructions: Option<String>,
) {
    let runner = handles
        .bridges
        .get(&session)
        .map(|bridge| std::sync::Arc::clone(bridge.runner()));
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let result = match runner {
            Some(runner) => {
                let mut clock = now_ms;
                runner
                    .request_compaction(instructions, &mut clock)
                    .await
                    .map_err(|error| error.to_string())
            }
            None => Err("no active session yet".to_owned()),
        };
        let _ = tx.send(EngineMessage::CompactionRequested { session, result });
    });
}

pub fn spawn_load_task_output(handles: &Handles, session: String, task_id: lh_core::TaskId) {
    let runner = handles
        .bridges
        .get(&session)
        .map(|bridge| std::sync::Arc::clone(bridge.runner()));
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let output = match runner {
            Some(runner) => runner
                .task_output(&task_id, 0)
                .await
                .map(|query| query.output)
                .map_err(|error| error.to_string()),
            None => Err("no active session".to_owned()),
        };
        let _ = tx.send(EngineMessage::TaskOutputLoaded {
            session,
            task_id: task_id.as_str().to_owned(),
            output,
        });
    });
}

pub fn spawn_store_api_key(handles: &Handles, provider: String, key: String) {
    let credentials = handles.credentials.clone();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let result = login::store_api_key(&credentials, &provider, &key, now_ms()).await;
        let _ = tx.send(EngineMessage::CredentialStored { provider, result });
    });
}

pub fn spawn_remove_credential(handles: &Handles, provider: String, method: String) {
    let credentials = handles.credentials.clone();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let result = login::remove(&credentials, &provider, &method).await;
        let _ = tx.send(EngineMessage::CredentialRemoved { provider, result });
    });
}

pub fn spawn_refresh_providers(handles: &Handles) {
    let declarations: Vec<lh_core::ProviderDeclaration> =
        handles.providers.declarations().cloned().collect();
    let credentials = handles.credentials.clone();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let choices = resolve_provider_choices(&declarations, &credentials).await;
        let _ = tx.send(EngineMessage::ProvidersRefreshed(choices));
    });
}

pub async fn resolve_provider_choices(
    declarations: &[lh_core::ProviderDeclaration],
    credentials: &lh_core::CredentialStore,
) -> Vec<crate::login::ProviderChoice> {
    let mut choices = Vec::with_capacity(declarations.len());
    for declaration in declarations {
        let method = declaration.auth.method_name().to_owned();
        let stored = login::present(credentials, &declaration.id, &method).await;
        let env_set = declaration
            .auth
            .env_var_name(&declaration.id)
            .is_some_and(|name| std::env::var(&name).is_ok_and(|val| !val.trim().is_empty()));
        choices.push(crate::login::ProviderChoice {
            id: declaration.id.clone(),
            method,
            is_login: declaration.auth.is_login(),
            configured: declaration.auth.is_none() || stored || env_set,
        });
    }
    choices.sort_by(|left, right| left.id.cmp(&right.id));
    choices
}

pub async fn load_history_blocks(runner: &lh_core::SessionRunner) -> Vec<Block> {
    let mut entries = Vec::new();
    let mut after = None;
    loop {
        let Ok(page) = runner.history_page(after, PAGE_SIZE).await else {
            break;
        };
        if page.is_empty() {
            break;
        }
        after = Some(page[page.len() - 1].ordinal);
        entries.extend(page);
    }
    entries_to_blocks(&entries)
}

async fn load_tree_entries(runner: &lh_core::SessionRunner) -> Vec<TreeEntry> {
    let mut entries = Vec::new();
    let mut after = None;
    loop {
        let Ok(page) = runner.history_page(after, PAGE_SIZE).await else {
            break;
        };
        if page.is_empty() {
            break;
        }
        after = Some(page[page.len() - 1].ordinal);
        entries.extend(page);
    }
    entries
        .iter()
        .filter_map(|entry| match entry.kind {
            EntryKind::UserMessage => {
                let text = serde_json::from_str::<String>(&entry.payload).unwrap_or_default();
                let compact = compact_snippet(&text, 64);
                Some(TreeEntry {
                    ordinal: entry.ordinal,
                    label: format!("#{} you: {compact}", entry.ordinal.0),
                })
            }
            EntryKind::AssistantMessage => {
                let text = serde_json::from_str::<String>(&entry.payload).unwrap_or_default();
                let compact = compact_snippet(&text, 64);
                Some(TreeEntry {
                    ordinal: entry.ordinal,
                    label: format!("#{} assistant: {compact}", entry.ordinal.0),
                })
            }
            _ => None,
        })
        .collect()
}

fn compact_snippet(text: &str, max_chars: usize) -> String {
    let single: String = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if single.chars().count() <= max_chars {
        single
    } else {
        let prefix: String = single.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{prefix}…")
    }
}

pub fn entries_to_blocks(entries: &[MessageEntry]) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    for entry in entries {
        match entry.kind {
            EntryKind::UserMessage => {
                if let Ok(text) = serde_json::from_str::<String>(&entry.payload) {
                    if lh_core::is_task_notification(&text) {
                        blocks.push(Block::System { text });
                    } else {
                        blocks.push(Block::User { text });
                    }
                }
            }
            EntryKind::AssistantMessage => {
                if let Ok(text) = serde_json::from_str::<String>(&entry.payload) {
                    blocks.push(Block::Assistant {
                        thinking: None,
                        text,
                    });
                }
            }
            EntryKind::ToolCall => {
                if let Ok(call) = serde_json::from_str::<ToolCall>(&entry.payload) {
                    blocks.push(Block::Tool {
                        call_id: call.call_id,
                        tool_name: call.tool_name,
                        operation: call.arguments,
                        status: ToolStatus::Unknown,
                        duration_ms: 0,
                        output: None,
                        output_file: None,
                        live_tail: None,
                    });
                }
            }
            EntryKind::ToolResult => {
                if let Ok(result) = serde_json::from_str::<ToolResult>(&entry.payload)
                    && let Some(Block::Tool {
                        status,
                        output,
                        output_file,
                        ..
                    }) = blocks
                        .iter_mut()
                        .rev()
                        .find(|block| block.tool_call_id() == Some(result.call_id.as_str()))
                {
                    *status = reload_status(&result);
                    let text = result.bounded_output.clone();
                    *output = text.map(|text| append_child_facts(text, &result));
                    *output_file = result.output_file.map(|file| file.path);
                }
            }
            EntryKind::SubtaskReport => {
                if let Ok(report) = lh_core::payload_subtask_report(&entry.payload) {
                    blocks.push(Block::System {
                        text: lh_core::render_subtask_report(&report),
                    });
                }
            }
            _ => {}
        }
    }
    blocks
}

fn append_child_facts(text: String, result: &ToolResult) -> String {
    match &result.child {
        Some(child) => format!(
            "{text}\n[subagent {} {}: child {}]",
            child.agent,
            child.status.as_str(),
            child.child_id.as_str()
        ),
        None => text,
    }
}

fn reload_status(result: &ToolResult) -> ToolStatus {
    use lh_core::{ExecutionOutcome, Termination};
    if matches!(result.termination, Some(Termination::Interrupted)) {
        return ToolStatus::Interrupted;
    }
    match result.execution_outcome {
        ExecutionOutcome::Completed => ToolStatus::Completed,
        ExecutionOutcome::Running => ToolStatus::Background,
        ExecutionOutcome::Failed => ToolStatus::Failed,
        ExecutionOutcome::Rejected => ToolStatus::Rejected,
        ExecutionOutcome::Unknown => ToolStatus::Unknown,
    }
}

pub fn config_keys(handles: &Handles) -> Vec<KeyRow> {
    let configuration = handles.writer.configuration();
    let names = [
        "approval.mode",
        "approval.reviewer.model",
        "approval.reviewer.effort",
        "model",
        "thinking",
        "theme",
        "notifications.enabled",
        "keymap.overrides",
        "subagents.backend",
        "subagents.default_model",
        "subagents.models.explore",
        "subagents.models.general",
        "subagents.general.enabled",
        "subagents.max_concurrent",
        "workflows.backend",
        "workflows.default_model",
        "research.search_tools",
        "research.fetch_tools",
        "research.default_depth",
        "research.parallel",
        "research.model",
        "debug_log.max_bytes",
        "debug_log.max_files",
    ];
    let mut rows: Vec<KeyRow> = names
        .iter()
        .map(|name| KeyRow {
            name: (*name).to_owned(),
            value: configuration.resolved_text(name).unwrap_or("").to_owned(),
            source: configuration.source(name),
            options: key_options(name, handles),
        })
        .collect();

    for name in &handles.extension_config_keys {
        if rows.iter().any(|row| row.name == *name) {
            continue;
        }
        rows.push(KeyRow {
            name: name.clone(),
            value: configuration.resolved_text(name).unwrap_or("").to_owned(),
            source: configuration.source(name),
            options: None,
        });
    }
    for (name, value, source) in configuration.resolved_under("ext.") {
        if rows.iter().any(|row| row.name == name) {
            continue;
        }
        rows.push(KeyRow {
            name: name.to_owned(),
            value: value.to_owned(),
            source,
            options: None,
        });
    }
    for (name, value, source) in configuration.resolved_under(lh_core::EXTERNAL_PREFIX) {
        rows.push(KeyRow {
            name: name.to_owned(),
            value: value.to_owned(),
            source,
            options: None,
        });
    }
    rows.push(KeyRow {
        name: crate::config::ADD_KEY_ROW.to_owned(),
        value: String::new(),
        source: None,
        options: None,
    });
    rows
}

fn key_options(name: &str, handles: &Handles) -> Option<Vec<String>> {
    match name {
        "theme" => Some(theme::available_themes(&handles.workspace_root)),
        "approval.mode" => {
            let mut modes = vec!["manual", "allow_edits", "auto"];
            if cfg!(feature = "bundled") {
                modes.push("more_auto");
            }
            modes.push("yolo");
            Some(modes.into_iter().map(str::to_owned).collect())
        }
        "thinking" => Some(
            ["0", "0.25", "0.5", "0.75", "1"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
        ),
        "notifications.enabled" | "subagents.general.enabled" => {
            Some(vec!["true".to_owned(), "false".to_owned()])
        }
        "research.default_depth" => Some(
            ["quick", "standard", "deep"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
        ),
        "subagents.backend" | "workflows.backend" => {
            Some(vec!["lh".to_owned(), "external".to_owned()])
        }
        _ => None,
    }
}
