use std::sync::Arc;

use crate::{
    configuration::{Configuration, ConfigurationKey},
    provider::{Provider, ThinkingKey, ThinkingValue},
    session_events::ResearchRunState,
    tools::ToolRole,
};

use super::{
    database::{
        ResearchDatabase, generate_run_id, open_existing_research_database, open_research_database,
    },
    error::ResearchError,
    keys::{
        ResearchDefaultDepthKey, ResearchEffortKey, ResearchFetchToolsKey, ResearchModelKey,
        ResearchParallelKey, ResearchSearchToolsKey,
    },
    runner::ResearchRunRequest,
    store::ResearchStore,
    telemetry::build_completed_outcome,
    types::{DepthProfile, ResearchOutcome, ResearchRunRecord},
};

pub(super) struct BootstrappedRun {
    pub database: ResearchDatabase,
    pub run_record: ResearchRunRecord,
    pub provider: Arc<dyn Provider>,
    pub model: String,
    pub thinking: f64,
    pub profile: DepthProfile,
    pub search_tools: Vec<String>,
    pub fetch_tools: Vec<String>,
}

pub(super) enum LaunchResolution {
    AlreadyCompleted(ResearchOutcome),
    Ready(Box<BootstrappedRun>),
}

pub(super) async fn bootstrap_run(
    request: &ResearchRunRequest<'_>,
) -> Result<LaunchResolution, ResearchError> {
    let config = request.configuration.get();
    let (provider, model) = resolve_provider_and_model(request, &config)?;
    let thinking = ResearchEffortKey::resolve(&config)
        .map(ThinkingValue::as_f64)
        .unwrap_or_else(|| {
            if config.source(ThinkingKey::NAME).is_some() {
                ThinkingKey::resolve(&config).as_f64()
            } else {
                request.thinking
            }
        });
    let search_tools = request.launch.search_tools.clone().unwrap_or_else(|| {
        let configured = ResearchSearchToolsKey::resolve(&config);
        if configured.is_empty() {
            request.tools.tools_with_role(ToolRole::WebSearch)
        } else {
            configured
        }
    });
    let fetch_tools = request.launch.fetch_tools.clone().unwrap_or_else(|| {
        let configured = ResearchFetchToolsKey::resolve(&config);
        if configured.is_empty() {
            request.tools.tools_with_role(ToolRole::WebFetch)
        } else {
            configured
        }
    });

    let (database, run_record) = match &request.launch.resume {
        Some(run_id) => {
            let Some(db) = open_existing_research_database(&request.workspace_root, run_id).await?
            else {
                return Err(ResearchError::RunNotFound {
                    run_id: run_id.as_str().to_owned(),
                });
            };
            let store = ResearchStore::new(&db);
            let Some(mut existing) = store.run().await? else {
                return Err(ResearchError::RunNotFound {
                    run_id: run_id.as_str().to_owned(),
                });
            };
            if existing.state == ResearchRunState::Completed {
                return Ok(LaunchResolution::AlreadyCompleted(
                    build_completed_outcome(&store, &existing).await?,
                ));
            }
            existing.state = ResearchRunState::Running;
            existing.stop_reason = None;
            existing.updated_at = request.now;
            existing.ended_at = None;
            store.update_run(&existing).await?;
            (db, existing)
        }
        None => {
            let question = request
                .launch
                .question
                .as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .ok_or_else(|| ResearchError::ModelResponse {
                    stage: "launch".to_owned(),
                    detail: "question must not be empty".to_owned(),
                })?
                .to_owned();
            let depth = request
                .launch
                .depth
                .unwrap_or_else(|| ResearchDefaultDepthKey::resolve(&config));
            let profile = DepthProfile::for_depth(depth);
            let parallel = request
                .launch
                .parallel
                .unwrap_or_else(|| ResearchParallelKey::resolve(&config));
            let token_budget = request.launch.token_budget.unwrap_or(profile.token_budget);
            let run_id = generate_run_id(request.now);
            let db = open_research_database(&request.workspace_root, &run_id).await?;
            let store = ResearchStore::new(&db);
            let record = ResearchRunRecord {
                run_id,
                question,
                depth,
                parent_session_id: request.launch.parent_session_id.clone(),
                context_brief: request.launch.context_brief.clone(),
                parallel,
                token_budget,
                reserve_percent: profile.reserve_percent,
                max_rounds: profile.max_rounds,
                max_parallel_scouts: profile.max_parallel_scouts,
                max_fetches_per_round: profile.max_fetches_per_round,
                max_tool_calls: profile.max_tool_calls,
                max_no_progress: profile.max_no_progress,
                max_failed_attempts: profile.max_failed_attempts,
                state: ResearchRunState::Running,
                stop_reason: None,
                current_round: 0,
                consecutive_no_progress: 0,
                consecutive_failures: 0,
                outline: Vec::new(),
                report_markdown: None,
                report_json: None,
                created_at: request.now,
                updated_at: request.now,
                ended_at: None,
            };
            store.create_run(&record).await?;
            (db, record)
        }
    };

    let profile = DepthProfile {
        depth: run_record.depth,
        token_budget: run_record.token_budget,
        reserve_percent: run_record.reserve_percent,
        max_rounds: run_record.max_rounds,
        max_parallel_scouts: run_record.max_parallel_scouts,
        max_fetches_per_round: run_record.max_fetches_per_round,
        max_tool_calls: run_record.max_tool_calls,
        max_no_progress: run_record.max_no_progress,
        max_failed_attempts: run_record.max_failed_attempts,
        output_shape: DepthProfile::for_depth(run_record.depth).output_shape,
    };

    Ok(LaunchResolution::Ready(Box::new(BootstrappedRun {
        database,
        run_record,
        provider,
        model,
        thinking,
        profile,
        search_tools,
        fetch_tools,
    })))
}

fn resolve_provider_and_model(
    request: &ResearchRunRequest<'_>,
    config: &Configuration,
) -> Result<(Arc<dyn Provider>, String), ResearchError> {
    if let Some(reference) = ResearchModelKey::resolve(config)
        && let Some(factory) = &request.provider_factory
    {
        let resolved =
            factory
                .resolve(&reference)
                .map_err(|error| ResearchError::ModelResolution {
                    detail: error.to_string(),
                })?;
        return Ok((resolved.provider, reference.as_str().to_owned()));
    }
    Ok((Arc::clone(&request.provider), request.model.clone()))
}
