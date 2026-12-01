use std::collections::{BTreeSet, HashMap};

use lh_core::{EntryKind, MessageEntry, ToolCall, ToolResult, WriteScope};

use super::state::{AppState, ConfigOpenTarget, EngineMessage};
use crate::{
    config::{self, AcpAgentSummary, ConfigSnapshot, KeyRow},
    engine::now_ms,
    login,
    models::{self, ModelPickerTarget, ModelSlot},
    sessions,
    startup::Handles,
    theme,
    transcript::{Block, SystemVisibility, ToolStatus},
};

const PAGE_SIZE: std::num::NonZeroU16 = match std::num::NonZeroU16::new(200) {
    Some(value) => value,
    None => std::num::NonZeroU16::MIN,
};

pub fn spawn_load_models(
    handles: &Handles,
    target: ModelPickerTarget,
    provider_filter: Option<String>,
    scope: WriteScope,
    focus_effort: bool,
) {
    let fetcher = handles.catalog.clone();
    let providers = handles.providers.clone();
    let credentials = handles.credentials.clone();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let catalog = models::load_all_models(
            &fetcher,
            &providers,
            &credentials,
            provider_filter.as_deref(),
            now_ms(),
        )
        .await;
        let _ = tx.send(EngineMessage::ModelsLoaded {
            target,
            scope,
            focus_effort,
            catalog,
        });
    });
}

pub fn spawn_load_config_model_slot(handles: &Handles, slot: ModelSlot, scope: WriteScope) {
    let fetcher = handles.catalog.clone();
    let providers = handles.providers.clone();
    let credentials = handles.credentials.clone();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let catalog =
            models::load_all_models(&fetcher, &providers, &credentials, None, now_ms()).await;
        let _ = tx.send(EngineMessage::ConfigModelSlotLoaded {
            slot,
            scope,
            catalog,
        });
    });
}

pub fn spawn_load_onboarding_models(handles: &Handles, scope: WriteScope) {
    let fetcher = handles.catalog.clone();
    let providers = handles.providers.clone();
    let credentials = handles.credentials.clone();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let catalog =
            models::load_all_models(&fetcher, &providers, &credentials, None, now_ms()).await;
        let _ = tx.send(EngineMessage::OnboardingModelsLoaded { scope, catalog });
    });
}

async fn lookup_model_levels(catalog_store: &lh_core::CatalogStore, reference: &str) -> Vec<String> {
    if let Some((provider_id, model_id)) = reference.split_once('/')
        && let Ok(Some(cached)) = catalog_store.read(provider_id).await
        && let Some(entry) = cached.entries.iter().find(|entry| entry.id == model_id)
        && !entry.thinking_levels.is_empty()
    {
        return entry.thinking_levels.clone();
    }
    lh_core::infer_thinking(reference, None).0
}

pub fn spawn_load_sessions(handles: &Handles) {
    let workspace_root = handles.workspace_root.clone();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let listings = sessions::load(&workspace_root).await;
        let _ = tx.send(EngineMessage::SessionsLoaded(listings));
    });
}

pub fn spawn_refresh_skills(handles: &Handles) {
    let workspace_root = handles.workspace_root.clone();
    let current_dir = handles.current_dir.clone();
    let home = handles.home.clone();
    let tx = handles.engine_tx.clone();
    tokio::task::spawn_blocking(move || {
        let catalog = lh_core::bootstrap::discover_skills(
            &workspace_root,
            Some(&current_dir),
            Some(&home),
        );
        let _ = tx.send(EngineMessage::SkillsLoaded(catalog));
    });
}

pub fn spawn_load_skill(
    handles: &Handles,
    session: String,
    name: String,
    args: String,
    typed: Option<String>,
) {
    let workspace_root = handles.workspace_root.clone();
    let current_dir = handles.current_dir.clone();
    let home = handles.home.clone();
    let tx = handles.engine_tx.clone();
    tokio::task::spawn_blocking(move || {
        let skill = lh_core::bootstrap::load_skill(
            &workspace_root,
            Some(&current_dir),
            Some(&home),
            &name,
        );
        let _ = tx.send(EngineMessage::SkillLoaded {
            session,
            name,
            args,
            typed,
            skill,
        });
    });
}

pub fn spawn_load_config(handles: &Handles, state: &AppState, target: Option<ConfigOpenTarget>) {
    let configuration = handles.writer.configuration();
    let keys = config_keys(handles);
    let mut extensions = refresh_extension_summaries(&handles.loaded_extensions, configuration);
    let acp_agents: Vec<AcpAgentSummary> = extensions
        .iter()
        .filter_map(|ext| ext.acp_agent.clone())
        .collect();
    let workflows = lh_core::discover_workflows(&handles.home, &handles.workspace_root);
    let external_agents = collect_external_agent_names(configuration);
    let (search_tools, fetch_tools) = collect_research_tools(&extensions);
    let model_refs: Vec<String> = ModelSlot::ALL
        .iter()
        .filter_map(|slot| configuration.resolved_text(slot.model_key()).map(str::to_owned))
        .filter(|val| !val.trim().is_empty())
        .collect();
    let catalog_store = handles.catalog_store.clone();
    let credentials = handles.credentials.clone();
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

        for extension in &mut extensions {
            let provider = lh_core::extension_secret_provider_id(&extension.name);
            for secret in &mut extension.secrets {
                let stored = matches!(
                    credentials.get(&provider, &secret.name).await,
                    Ok(Some(lh_core::Credential::ApiKey { .. }))
                );
                secret.configured = stored || std::env::var(&secret.env_var).is_ok_and(|value| !value.is_empty());
            }
        }

        let mut model_levels = HashMap::new();
        for reference in model_refs {
            let levels = lookup_model_levels(&catalog_store, &reference).await;
            model_levels.insert(reference, levels);
        }

        let snapshot = ConfigSnapshot {
            keys,
            grants,
            sandbox_range,
            extensions,
            acp_agents,
            workflows,
            external_agents,
            search_tools,
            fetch_tools,
            model_levels,
        };
        let _ = tx.send(EngineMessage::ConfigLoaded {
            snapshot: Box::new(snapshot),
            target,
        });
    });
}

pub fn refresh_extension_summaries(
    extensions: &[crate::config::ExtensionSummary],
    configuration: &lh_core::Configuration,
) -> Vec<crate::config::ExtensionSummary> {
    extensions
        .iter()
        .map(|ext| {
            let mut updated = ext.clone();
            if let Some(agent) = &mut updated.acp_agent {
                let prefix = format!("{}{}.", lh_core::EXTERNAL_PREFIX, agent.name);
                agent.enabled = !configuration
                    .resolved_text(&format!("{prefix}enabled"))
                    .is_some_and(|val| val.trim().eq_ignore_ascii_case("false"));
                if let Some(cmd) = configuration.resolved_text(&format!("{prefix}command"))
                    && !cmd.trim().is_empty()
                {
                    agent.command = cmd.trim().to_owned();
                }
                agent.found_path = crate::config::find_in_path(&agent.command);
            }
            updated
        })
        .collect()
}

fn collect_external_agent_names(configuration: &lh_core::Configuration) -> Vec<String> {
    let mut names = BTreeSet::new();
    for (key, _, _) in configuration.resolved_under(lh_core::EXTERNAL_PREFIX) {
        if let Some(rest) = key.strip_prefix(lh_core::EXTERNAL_PREFIX)
            && let Some((name, _)) = rest.split_once('.')
            && !name.is_empty()
        {
            names.insert(name.to_owned());
        }
    }
    names.into_iter().collect()
}

fn collect_research_tools(extensions: &[crate::config::ExtensionSummary]) -> (Vec<String>, Vec<String>) {
    let mut search = BTreeSet::new();
    let mut fetch = BTreeSet::new();
    for ext in extensions {
        for tool in &ext.tools {
            match tool.role {
                lh_core::ToolRole::WebSearch => {
                    search.insert(tool.name.clone());
                }
                lh_core::ToolRole::WebFetch => {
                    fetch.insert(tool.name.clone());
                }
                lh_core::ToolRole::General => {}
            }
        }
    }
    (search.into_iter().collect(), fetch.into_iter().collect())
}

pub fn spawn_load_files(
    handles: &mut Handles,
    request_id: u64,
    session: String,
    prefix: String,
) {
    if let Some(token) = handles.file_completion_job.take() {
        token.cancel();
    }
    let cancellation = tokio_util::sync::CancellationToken::new();
    handles.file_completion_job = Some(cancellation.clone());
    let workspace_root = handles.workspace_root.clone();
    let tx = handles.engine_tx.clone();
    tokio::task::spawn_blocking(move || {
        let files = crate::composer::complete_files(&workspace_root, &prefix, 100, &cancellation);
        if !cancellation.is_cancelled() {
            let _ = tx.send(EngineMessage::FilesLoaded {
                request_id,
                session,
                prefix,
                files,
            });
        }
    });
}

pub fn spawn_load_tree(handles: &Handles, session: String) {
    let runner = handles
        .bridges
        .get(&session)
        .map(|bridge| std::sync::Arc::clone(bridge.runner()));
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let (entries, active_leaf) = match runner {
            Some(runner) => load_tree_entries(&runner).await,
            None => (Vec::new(), None),
        };
        let _ = tx.send(EngineMessage::TreeLoaded {
            session,
            entries,
            active_leaf,
        });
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
        let (report, totals) = match runner {
            Some(runner) => {
                let report = runner
                    .context_report()
                    .await
                    .map(Box::new)
                    .map_err(|error| error.to_string());
                let totals = runner.usage_totals().await.ok().map(Box::new);
                (report, totals)
            }
            None => (
                Err("no active session yet; send a message first".to_owned()),
                None,
            ),
        };
        let _ = tx.send(EngineMessage::ContextLoaded {
            session,
            report,
            totals,
        });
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
                .map(|query| crate::tasks::TaskOutput {
                    summary: query.record.summary(),
                    started_at: query.record.started_at,
                    ended_at: query.record.ended_at,
                    output: query.output,
                })
                .map_err(|error| error.to_string()),
            None => Err("no active session".to_owned()),
        };
        let _ = tx.send(EngineMessage::TaskOutputLoaded { session, output });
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
            auth_is_none: declaration.auth.is_none(),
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

async fn load_tree_entries(
    runner: &lh_core::SessionRunner,
) -> (Vec<MessageEntry>, Option<lh_core::EntryOrdinal>) {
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
    let active_leaf = runner.active_leaf().await.ok().flatten();
    (entries, active_leaf)
}

pub fn entries_to_blocks(entries: &[MessageEntry]) -> Vec<Block> {
    let mask = lh_core::plan_mask(entries);
    let mut blocks: Vec<Block> = Vec::new();
    for entry in entries {
        match entry.kind {
            EntryKind::UserMessage => {
                if let Ok(text) = serde_json::from_str::<String>(&entry.payload) {
                    if lh_core::is_task_notification(&text) {
                        blocks.push(Block::System {
                            text,
                            visibility: SystemVisibility::SentToModel,
                        });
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
                    let is_masked = mask.contains(&call.call_id);
                    blocks.push(Block::Tool {
                        call_id: call.call_id,
                        tool_name: call.tool_name,
                        operation: call.arguments,
                        status: ToolStatus::Unknown,
                        duration_ms: 0,
                        output: None,
                        output_file: None,
                        live_tail: None,
                        masked: is_masked,
                    });
                }
            }
            EntryKind::ToolResult => {
                if let Ok(result) = serde_json::from_str::<ToolResult>(&entry.payload)
                    && let Some(Block::Tool {
                        status,
                        output,
                        output_file,
                        masked,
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
                    *masked = mask.contains(&result.call_id);
                }
            }
            EntryKind::SubtaskReport => {
                if let Ok(report) = lh_core::payload_subtask_report(&entry.payload) {
                    blocks.push(Block::System {
                        text: lh_core::render_subtask_report(&report),
                        visibility: SystemVisibility::SentToModel,
                    });
                }
            }
            EntryKind::CompactionSummary => {
                blocks.push(Block::System {
                    text: String::new(),
                    visibility: SystemVisibility::CompactionDivider,
                });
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
        "edit.mode",
        "edit.apply_model",
        "edit.apply_effort",
        "theme",
        "notifications.enabled",
        "keymap.overrides",
        "subagents.backend",
        "subagents.default_model",
        "subagents.default_effort",
        "subagents.models.explore",
        "subagents.efforts.explore",
        "subagents.models.general",
        "subagents.efforts.general",
        "subagents.general.enabled",
        "dynamic_workflows.backend",
        "dynamic_workflows.default_model",
        "dynamic_workflows.default_effort",
        "research.search_tools",
        "research.fetch_tools",
        "research.default_depth",
        "research.parallel",
        "research.model",
        "research.effort",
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
    rows
}

fn key_options(name: &str, handles: &Handles) -> Option<Vec<String>> {
    match name {
        "edit.mode" => Some(
            ["exact", "hashline", "search_replace", "patch", "lazy"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
        ),
        "theme" => Some(theme::available_themes(&handles.workspace_root)),
        "approval.mode" => {
            let mut modes = vec!["manual", "allow_edits", "auto"];
            if cfg!(feature = "bundled") {
                modes.push("more_auto");
            }
            modes.push("yolo");
            Some(modes.into_iter().map(str::to_owned).collect())
        }
        "notifications.enabled" | "subagents.general.enabled" | "research.parallel" => {
            Some(vec!["true".to_owned(), "false".to_owned()])
        }
        "research.default_depth" => Some(
            ["quick", "standard", "deep"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
        ),
        _ => None,
    }
}
