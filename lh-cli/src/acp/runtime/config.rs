use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};

use agent_client_protocol::{Error, Result};
use lh_core::api::{
    extensions::FailClosedTrust,
    models::{ModelKey, ModelReference, ProtocolKey, Provider, ThinkingKey},
    session::{EventSink, ExtensionRequest, NativeDelegation, SessionCapabilities, SessionEvent},
    tools::{ApprovalMode, EditModeKey, LongCommands, ModelReviewer, ToolRegistry},
};
use lh_core::bootstrap;

use super::session::AcpSession;
use crate::{
    acp::{
        config_options::{
            build_config_options, parse_mode_id, parse_thought_level_id, thinking_to_level_id,
        },
        domain::ConfigOptionIr,
        elicitation::AcpAsker,
        model_catalog::{
            collect_model_choices, credential_present, refresh_empty_provider_catalogs,
            refresh_stale_provider_catalogs,
        },
        permissions::AcpAnswerer,
        strings,
    },
    engine::{SideModels, UnavailableProvider, now_ms, switch_model},
};

pub(super) struct SessionControlParts {
    pub(super) capabilities: SessionCapabilities,
    pub(super) reviewer: Arc<ModelReviewer>,
    pub(super) reviewer_follows_main: bool,
}

struct ResolvedRuntimeProviders {
    provider: Arc<dyn Provider>,
    model: String,
}

impl AcpSession {
    pub(crate) async fn config_options(&self) -> Vec<ConfigOptionIr> {
        let mode = self.runner.approval_mode();
        let current_model = self.runner.model();
        let thinking = self.runner.thinking();
        let (providers, catalog, credentials) = {
            let runtime = self.workspace.runtime.read().await;
            (
                runtime.providers().clone(),
                runtime.catalog_store().clone(),
                runtime.credentials().clone(),
            )
        };
        let models =
            collect_model_choices(&current_model, &providers, &catalog, &credentials).await;
        let thought_levels = providers.thinking_levels(&catalog, &current_model).await;
        build_config_options(
            mode,
            cfg!(feature = "bundled"),
            &current_model,
            &models,
            thinking,
            &thought_levels,
        )
    }

    pub(crate) async fn refresh_stale_catalogs(&self) -> bool {
        let (fetcher, providers, catalog, credentials) = {
            let runtime = self.workspace.runtime.read().await;
            (
                runtime.catalog_fetcher().clone(),
                runtime.providers().clone(),
                runtime.catalog_store().clone(),
                runtime.credentials().clone(),
            )
        };
        refresh_stale_provider_catalogs(&fetcher, &providers, &catalog, &credentials, now_ms())
            .await
    }

    pub(crate) async fn refresh_empty_catalogs(&self) -> bool {
        let (fetcher, providers, catalog, credentials) = {
            let runtime = self.workspace.runtime.read().await;
            (
                runtime.catalog_fetcher().clone(),
                runtime.providers().clone(),
                runtime.catalog_store().clone(),
                runtime.credentials().clone(),
            )
        };
        refresh_empty_provider_catalogs(&fetcher, &providers, &catalog, &credentials, now_ms())
            .await
    }

    pub(crate) async fn refresh_empty_catalogs_briefly(&self) {
        let _ = tokio::time::timeout(
            std::time::Duration::from_millis(1800),
            self.refresh_empty_catalogs(),
        )
        .await;
    }

    pub(crate) async fn set_mode_id(&self, mode_id: &str) -> Result<ApprovalMode> {
        let Some(mode) = parse_mode_id(mode_id, cfg!(feature = "bundled")) else {
            return Err(Error::invalid_params()
                .data(rust_i18n::t!(strings::ERROR_UNKNOWN_MODE, mode = mode_id).to_string()));
        };
        let resolved = mode.resolved_for_variant(cfg!(feature = "bundled"));
        self.runner.set_approval_mode_override(resolved, now_ms());
        Ok(resolved)
    }

    pub(crate) async fn set_model_id(&self, model_id: &str) -> Result<()> {
        let Some(reference) = ModelReference::parse(model_id) else {
            return Err(Error::invalid_params()
                .data(rust_i18n::t!(strings::ERROR_INVALID_MODEL, model = model_id).to_string()));
        };
        let (declaration, factory, credentials) = {
            let runtime = self.workspace.runtime.read().await;
            let (declaration, _) = runtime
                .providers()
                .resolve_model(&reference)
                .map_err(|error| Error::invalid_params().data(error.to_string()))?;
            (
                declaration.clone(),
                runtime.provider_factory().clone(),
                runtime.credentials().clone(),
            )
        };
        if !credential_present(&declaration, &credentials).await {
            return Err(Error::invalid_params().data(
                rust_i18n::t!(
                    strings::ERROR_PROVIDER_NO_CREDENTIAL,
                    provider = declaration.id.as_str()
                )
                .to_string(),
            ));
        }
        let resolved = factory
            .resolve(&reference)
            .map_err(|error| Error::invalid_params().data(error.to_string()))?;
        let reviewer = self.reviewer_follows_main.then_some(self.reviewer.as_ref());
        switch_model(&self.runner, reviewer, resolved.provider, model_id)
            .await
            .map_err(|error| Error::internal_error().data(error.to_string()))
    }

    pub(crate) async fn set_thought_level_id(&self, level_id: &str) -> Result<()> {
        let current_model = self.runner.model();
        let (providers, catalog) = {
            let runtime = self.workspace.runtime.read().await;
            (runtime.providers().clone(), runtime.catalog_store().clone())
        };
        let levels = providers.thinking_levels(&catalog, &current_model).await;
        let Some(thinking) = parse_thought_level_id(level_id, &levels) else {
            let supported = if levels.is_empty() {
                rust_i18n::t!(strings::THOUGHT_LEVELS_OFF_ONLY).to_string()
            } else {
                rust_i18n::t!(strings::THOUGHT_LEVELS_LIST, levels = levels.join(", ")).to_string()
            };
            return Err(Error::invalid_params().data(
                rust_i18n::t!(
                    strings::ERROR_INVALID_THOUGHT_LEVEL,
                    level = level_id,
                    supported = supported.as_str()
                )
                .to_string(),
            ));
        };
        self.runner.set_thinking(thinking);
        Ok(())
    }

    pub(crate) async fn reload_workspace(&self) -> Result<String> {
        let mut runtime = self.workspace.runtime.write().await;
        runtime
            .reload_extensions(
                &[],
                crate::startup::frontend_config_keys(),
                &FailClosedTrust,
                Arc::new(AtomicBool::new(false)),
                now_ms(),
            )
            .await
            .map_err(|error| Error::internal_error().data(error.to_string()))?;
        let ext_count = runtime.extensions().extensions.len();
        let provider_count = runtime.providers().declarations().count();
        let error_count = runtime.extensions().errors.len() + runtime.provider_errors().len();
        if error_count == 0 {
            Ok(rust_i18n::t!(
                strings::RELOADED,
                extensions = ext_count.to_string(),
                providers = provider_count.to_string()
            )
            .to_string())
        } else {
            Ok(rust_i18n::t!(
                strings::RELOADED_WARNINGS,
                extensions = ext_count.to_string(),
                providers = provider_count.to_string(),
                warnings = error_count.to_string()
            )
            .to_string())
        }
    }

    pub(crate) async fn config_summary(&self) -> String {
        let runtime = self.workspace.runtime.read().await;
        let config = runtime.shared_configuration().get();
        let model = self.runner.model();
        let model_display = if model.is_empty() {
            rust_i18n::t!(strings::CONFIG_UNSET).to_string()
        } else {
            model.clone()
        };
        let levels = runtime
            .providers()
            .thinking_levels(runtime.catalog_store(), &model)
            .await;
        let effort = thinking_to_level_id(self.runner.thinking(), &levels);
        let protocol = ProtocolKey::resolve(&config).as_str();
        let mode = self.runner.approval_mode().as_str();
        let edit_mode = EditModeKey::resolve(&config).as_str();
        let mut provider_ids: Vec<&str> = runtime
            .providers()
            .declarations()
            .map(|decl| decl.id.as_str())
            .collect();
        provider_ids.sort();
        let providers = if provider_ids.is_empty() {
            rust_i18n::t!(strings::CONFIG_NONE).to_string()
        } else {
            provider_ids.join(", ")
        };
        rust_i18n::t!(
            strings::CONFIG_SUMMARY,
            model = model_display.as_str(),
            effort = effort.as_str(),
            protocol = protocol,
            mode = mode,
            edit_mode = edit_mode,
            providers = providers.as_str()
        )
        .to_string()
    }
}

pub(super) fn build_session_control_parts(
    runtime: &bootstrap::WorkspaceRuntime,
    current_dir: Option<PathBuf>,
    answerer: Arc<AcpAnswerer>,
    asker: Arc<AcpAsker>,
    events: Arc<dyn EventSink>,
    session_model: Option<&str>,
) -> SessionControlParts {
    let configuration = runtime.shared_configuration().get();
    let configured_model = ModelKey::resolve(&configuration).map(|r| r.as_str().to_owned());
    let default_model = session_model
        .filter(|model| !model.trim().is_empty())
        .map(str::to_owned)
        .or(configured_model);
    let thinking = ThinkingKey::resolve(&configuration).as_f64();

    let resolved = resolve_runtime_providers(runtime, default_model.as_deref());
    let side_models = SideModels::choose(
        runtime.provider_factory(),
        &configuration,
        &resolved.provider,
        &resolved.model,
    );
    for message in side_models.problems {
        events.emit(SessionEvent::SystemNotice { message });
    }
    let (apply_provider, apply_model) = side_models.apply.unzip();

    SessionControlParts {
        capabilities: SessionCapabilities {
            provider: resolved.provider,
            reviewer: Arc::clone(&side_models.reviewer) as Arc<dyn lh_core::api::tools::Reviewer>,
            answerer,
            asker,
            tools: ToolRegistry::new(),
            extensions: Some(ExtensionRequest {
                home: runtime.home().to_path_buf(),
                explicit_paths: Vec::new(),
                trust: Arc::new(FailClosedTrust),
            }),
            current_dir,
            events,
            model: resolved.model,
            thinking,
            configuration: runtime.shared_configuration(),
            apply_provider,
            apply_model,
            provider_factory: Some(runtime.provider_factory().clone()),
            native_delegation: NativeDelegation::Enabled,
            long_commands: LongCommands::StayInForeground,
        },
        reviewer: side_models.reviewer,
        reviewer_follows_main: side_models.reviewer_follows_main,
    }
}

fn resolve_runtime_providers(
    runtime: &bootstrap::WorkspaceRuntime,
    default_model: Option<&str>,
) -> ResolvedRuntimeProviders {
    let Some(reference) = default_model.and_then(ModelReference::parse) else {
        return ResolvedRuntimeProviders {
            provider: Arc::new(UnavailableProvider {
                reason: rust_i18n::t!(strings::ERROR_NO_MODEL).to_string(),
            }),
            model: String::new(),
        };
    };
    let provider = match runtime.provider_factory().resolve(&reference) {
        Ok(resolved) => resolved.provider,
        Err(error) => Arc::new(UnavailableProvider {
            reason: error.to_string(),
        }),
    };
    ResolvedRuntimeProviders {
        provider,
        model: reference.as_str().to_owned(),
    }
}
