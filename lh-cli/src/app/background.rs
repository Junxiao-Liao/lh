use std::collections::{BTreeSet, HashMap};

use lh_core::api::config::WriteScope;
use lh_core::api::session::MessageEntry;

use super::state::{AppState, ConfigOpenTarget, EngineMessage};
use crate::{
    config::{self, ConfigSnapshot, KeyRow},
    engine::now_ms,
    login,
    models::{self, ModelPickerTarget, ModelSlot},
    sessions,
    startup::Handles,
    transcript::Block,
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
    let fetcher = handles.catalog().clone();
    let providers = handles.providers().clone();
    let credentials = handles.credentials().clone();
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
    let fetcher = handles.catalog().clone();
    let providers = handles.providers().clone();
    let credentials = handles.credentials().clone();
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
    let fetcher = handles.catalog().clone();
    let providers = handles.providers().clone();
    let credentials = handles.credentials().clone();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let catalog =
            models::load_all_models(&fetcher, &providers, &credentials, None, now_ms()).await;
        let _ = tx.send(EngineMessage::OnboardingModelsLoaded { scope, catalog });
    });
}

async fn lookup_model_levels(
    catalog_store: &lh_core::api::models::CatalogStore,
    reference: &str,
) -> Vec<String> {
    if let Some((provider_id, model_id)) = reference.split_once('/')
        && let Ok(Some(cached)) = catalog_store.read(provider_id).await
        && let Some(entry) = cached.entries.iter().find(|entry| entry.id == model_id)
        && !entry.thinking_levels.is_empty()
    {
        return entry.thinking_levels.clone();
    }
    lh_core::api::models::infer_thinking(reference, None).0
}

pub fn spawn_load_sessions(handles: &Handles) {
    let workspace_root = handles.workspace_root().to_path_buf();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let listings = sessions::load(&workspace_root).await;
        let _ = tx.send(EngineMessage::SessionsLoaded(listings));
    });
}

pub fn spawn_refresh_skills(handles: &Handles) {
    let workspace_root = handles.workspace_root().to_path_buf();
    let current_dir = handles.current_dir.clone();
    let home = handles.home().to_path_buf();
    let tx = handles.engine_tx.clone();
    tokio::task::spawn_blocking(move || {
        let catalog =
            lh_core::bootstrap::discover_skills(&workspace_root, Some(&current_dir), Some(&home));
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
    let workspace_root = handles.workspace_root().to_path_buf();
    let current_dir = handles.current_dir.clone();
    let home = handles.home().to_path_buf();
    let tx = handles.engine_tx.clone();
    tokio::task::spawn_blocking(move || {
        let skill =
            lh_core::bootstrap::load_skill(&workspace_root, Some(&current_dir), Some(&home), &name);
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
    let configuration = handles.writer().configuration().clone();
    let keys = config_keys(handles);
    let base_extensions = handles.loaded_extensions.clone();
    let model_refs: Vec<String> = ModelSlot::ALL
        .iter()
        .filter_map(|slot| {
            configuration
                .resolved_text(slot.model_key())
                .map(str::to_owned)
        })
        .filter(|val| !val.trim().is_empty())
        .collect();
    let catalog_store = handles.catalog_store().clone();
    let credentials = handles.credentials().clone();
    let model_protocols_store = handles.model_protocols().clone();
    let project_grants = handles.project_grants().clone();
    let project_trust = handles.project_trust().clone();
    let root_id = state.root_session_id();
    let session_grants = handles
        .bridges
        .get(root_id)
        .map(|bridge| bridge.runner().session_grants());
    let active_runner = handles
        .bridges
        .get(root_id)
        .map(|bridge| std::sync::Arc::clone(bridge.runner()));
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let (grants, sandbox_range, model_protocols) = tokio::join!(
            async {
                match session_grants {
                    Some(session_grants) => {
                        config::load_grants(&project_grants, &project_trust, &session_grants).await
                    }
                    None => config::load_project_grants(&project_grants, &project_trust).await,
                }
            },
            load_sandbox_range(active_runner),
            async { model_protocols_store.list().await.unwrap_or_default() },
        );

        let mut extensions = base_extensions;
        let (search_tools, fetch_tools) = collect_deep_research_tools(&extensions);

        for extension in &mut extensions {
            let provider = lh_core::api::extensions::extension_secret_provider_id(&extension.name);
            let mut configured_secrets = std::collections::BTreeSet::new();
            for secret in &mut extension.secrets {
                let stored = matches!(
                    credentials.get(&provider, &secret.name).await,
                    Ok(Some(lh_core::api::models::Credential::ApiKey { .. }))
                );
                secret.configured =
                    stored || std::env::var(&secret.env_var).is_ok_and(|value| !value.is_empty());
                if secret.configured {
                    configured_secrets.insert(secret.name.clone());
                }
            }
            let mut config_values = std::collections::BTreeMap::new();
            for decl in &extension.config_keys {
                let full_key = lh_core::api::extensions::extension_config_key_name(&extension.name, &decl.name);
                if let Some(row) = keys.iter().find(|row| row.name == full_key) {
                    config_values.insert(decl.name.clone(), row.value.clone());
                }
            }
            let secret_decls: Vec<lh_core::api::extensions::SecretDecl> = extension
                .secrets
                .iter()
                .map(|secret| lh_core::api::extensions::SecretDecl {
                    name: secret.name.clone(),
                    label: secret.label.clone(),
                    required: secret.required,
                    env_var: Some(secret.env_var.clone()),
                    hosts: Vec::new(),
                    description: secret.description.clone(),
                })
                .collect();
            extension.validation_issues = lh_core::api::extensions::validate_extension_config(
                &extension.config_keys,
                &secret_decls,
                &config_values,
                &configured_secrets,
            );
            extension.config_values = config_values;
        }

        let mut model_levels = HashMap::new();
        for reference in model_refs {
            let levels = lookup_model_levels(&catalog_store, &reference).await;
            model_levels.insert(reference, levels);
        }

        let snapshot = ConfigSnapshot {
            keys,
            model_protocols,
            grants,
            sandbox_range,
            extensions,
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

#[cfg(feature = "bundled")]
async fn load_sandbox_range(
    active_runner: Option<std::sync::Arc<lh_core::api::session::SessionRunner>>,
) -> Option<Vec<String>> {
    match active_runner {
        Some(runner) => Some(runner.sandbox_range().await.full_lines()),
        None => None,
    }
}

#[cfg(not(feature = "bundled"))]
async fn load_sandbox_range(
    _active_runner: Option<std::sync::Arc<lh_core::api::session::SessionRunner>>,
) -> Option<Vec<String>> {
    None
}

fn collect_deep_research_tools(
    extensions: &[crate::config::ExtensionSummary],
) -> (Vec<String>, Vec<String>) {
    let mut search = BTreeSet::new();
    let mut fetch = BTreeSet::new();
    for ext in extensions {
        for tool in &ext.tools {
            match tool.role {
                lh_core::api::tools::ToolRole::WebSearch => {
                    search.insert(tool.name.clone());
                }
                lh_core::api::tools::ToolRole::WebFetch => {
                    fetch.insert(tool.name.clone());
                }
                lh_core::api::tools::ToolRole::General => {}
            }
        }
    }
    (search.into_iter().collect(), fetch.into_iter().collect())
}

pub fn spawn_load_files(handles: &mut Handles, request_id: u64, session: String, prefix: String) {
    if let Some(token) = handles.file_completion_job.take() {
        token.cancel();
    }
    let cancellation = tokio_util::sync::CancellationToken::new();
    handles.file_completion_job = Some(cancellation.clone());
    let workspace_root = handles.workspace_root().to_path_buf();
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

pub struct LoadedBranch {
    pub blocks: Vec<Block>,
    pub rewound_to_start: bool,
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
                let (report_res, totals_res) =
                    tokio::join!(runner.context_report(), runner.usage_totals());
                let report = report_res.map(Box::new).map_err(|error| error.to_string());
                let totals = totals_res.ok().map(Box::new);
                (report, totals)
            }
            None => (
                Err(rust_i18n::t!("app.no_active_session_yet_send").to_string()),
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

pub fn spawn_request_compaction(handles: &Handles, session: String, instructions: Option<String>) {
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
            None => Err(rust_i18n::t!("app.no_active_session_yet").to_string()),
        };
        let _ = tx.send(EngineMessage::CompactionRequested { session, result });
    });
}

pub fn spawn_load_task_output(handles: &Handles, session: String, task_id: lh_core::api::session::TaskId) {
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
                    command: query.record.command,
                    started_at: query.record.started_at,
                    ended_at: query.record.ended_at,
                    output: query.output,
                })
                .map_err(|error| error.to_string()),
            None => Err(rust_i18n::t!("app.no_active_session").to_string()),
        };
        let _ = tx.send(EngineMessage::TaskOutputLoaded { session, output });
    });
}

pub fn spawn_store_api_key(handles: &Handles, provider: String, key: String) {
    let credentials = handles.credentials().clone();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let result = login::store_api_key(&credentials, &provider, &key, now_ms()).await;
        let _ = tx.send(EngineMessage::CredentialStored { provider, result });
    });
}

pub fn spawn_remove_credential(handles: &Handles, provider: String, method: String) {
    let credentials = handles.credentials().clone();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let result = login::remove(&credentials, &provider, &method).await;
        let _ = tx.send(EngineMessage::CredentialRemoved { provider, result });
    });
}

pub fn spawn_refresh_providers(handles: &Handles) {
    let declarations: Vec<lh_core::api::models::ProviderDeclaration> =
        handles.providers().declarations().cloned().collect();
    let credentials = handles.credentials().clone();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let choices = resolve_provider_choices(&declarations, &credentials).await;
        let _ = tx.send(EngineMessage::ProvidersRefreshed(choices));
    });
}

pub async fn resolve_provider_choices(
    declarations: &[lh_core::api::models::ProviderDeclaration],
    credentials: &lh_core::api::models::CredentialStore,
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

pub async fn load_active_branch(runner: &lh_core::api::session::SessionRunner) -> LoadedBranch {
    let entries = runner.active_branch_entries().await.unwrap_or_default();
    let rewound_to_start = entries.is_empty()
        && runner
            .history_page(None, std::num::NonZeroU16::MIN)
            .await
            .is_ok_and(|page| !page.is_empty());
    LoadedBranch {
        blocks: entries_to_blocks(&entries),
        rewound_to_start,
    }
}

pub async fn load_history_blocks(runner: &lh_core::api::session::SessionRunner) -> Vec<Block> {
    let entries = runner.active_branch_entries().await.unwrap_or_default();
    entries_to_blocks(&entries)
}

async fn load_tree_entries(
    runner: &lh_core::api::session::SessionRunner,
) -> (Vec<MessageEntry>, Option<lh_core::api::session::EntryOrdinal>) {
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

pub use crate::transcript::entries_to_blocks;

pub fn config_keys(handles: &Handles) -> Vec<KeyRow> {
    config::build_config_keys(
        handles.writer().configuration(),
        &handles.extension_config_keys,
        handles.workspace_root(),
    )
}
