use std::collections::{BTreeSet, HashMap};

use lh_core::api::config::WriteScope;

use crate::{
    app::state::{AppState, ConfigOpenTarget, EngineMessage},
    config::{self, ConfigSnapshot, KeyRow},
    models::ModelSlot,
    startup::Handles,
};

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
    let mcp_server_store = handles.runtime.mcp_servers().clone();
    let project_grants = handles.project_grants().clone();
    let project_trust = handles.project_trust().clone();
    let workspace_root = handles.workspace_root().to_path_buf();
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
                        config::load_grants(
                            &project_grants,
                            &project_trust,
                            &session_grants,
                            &workspace_root,
                        )
                        .await
                    }
                    None => {
                        config::load_project_grants(
                            &project_grants,
                            &project_trust,
                            &workspace_root,
                        )
                        .await
                    }
                }
            },
            load_sandbox_range(active_runner),
            async { model_protocols_store.list().await.unwrap_or_default() },
        );

        let mut extensions = base_extensions;
        let (search_tools, fetch_tools) = collect_deep_research_tools(&extensions);
        populate_extension_state(&mut extensions, &keys, &credentials).await;

        let mut mcp_servers = Vec::new();
        for scope in [WriteScope::Global, WriteScope::Project] {
            mcp_servers.extend(mcp_server_store.list_scope(scope).await.unwrap_or_default());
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
            mcp_servers,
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

async fn populate_extension_state(
    extensions: &mut [crate::config::ExtensionSummary],
    keys: &[KeyRow],
    credentials: &lh_core::api::models::CredentialStore,
) {
    for extension in extensions {
        let provider = lh_core::api::extensions::extension_secret_provider_id(&extension.name);
        let mut configured_secrets = BTreeSet::new();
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
            let full_key =
                lh_core::api::extensions::extension_config_key_name(&extension.name, &decl.name);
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

pub fn config_keys(handles: &Handles) -> Vec<KeyRow> {
    config::build_config_keys(
        handles.writer().configuration(),
        &handles.extension_config_keys,
        handles.workspace_root(),
    )
}
