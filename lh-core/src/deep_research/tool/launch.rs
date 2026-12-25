use rust_i18n::t;
use std::sync::Arc;

use crate::{
    configuration::{Configuration, ConfigurationKey},
    provider::{Provider, ThinkingKey, ThinkingValue},
    session_events::DeepResearchRunState,
    store::DatabaseUseLock,
    tools::ToolRole,
};

use crate::deep_research::{
    database::{
        DeepResearchDatabase, generate_run_id, lock_deep_research_run, open_deep_research_database,
        open_existing_deep_research_database,
    },
    error::DeepResearchError,
    keys::{
        DeepResearchDefaultDepthKey, DeepResearchEffortKey, DeepResearchFetchToolsKey,
        DeepResearchModelKey, DeepResearchParallelKey, DeepResearchSearchToolsKey,
    },
    runner::DeepResearchRunRequest,
    store::DeepResearchStore,
    telemetry::build_completed_outcome,
    types::{DeepResearchOutcome, DeepResearchRunId, DeepResearchRunRecord, DepthProfile},
};

pub(in crate::deep_research) struct BootstrappedRun {
    pub database: DeepResearchDatabase,
    pub run_record: DeepResearchRunRecord,
    pub provider: Arc<dyn Provider>,
    pub model: String,
    pub thinking: f64,
    pub profile: DepthProfile,
    pub search_tools: Vec<String>,
    pub fetch_tools: Vec<String>,
}

pub(in crate::deep_research) enum LaunchResolution {
    AlreadyCompleted(DeepResearchOutcome),
    Ready {
        run_lock: DatabaseUseLock,
        run: Box<BootstrappedRun>,
    },
}

pub(in crate::deep_research) async fn bootstrap_run(
    request: &DeepResearchRunRequest<'_>,
) -> Result<LaunchResolution, DeepResearchError> {
    let config = request.configuration.get();
    let (provider, model) = resolve_provider_and_model(request, &config)?;
    let thinking = DeepResearchEffortKey::resolve(&config).map_or_else(
        || {
            if config.source(ThinkingKey::NAME).is_some() {
                ThinkingKey::resolve(&config).as_f64()
            } else {
                request.thinking
            }
        },
        ThinkingValue::as_f64,
    );
    let search_tools = request.launch.search_tools.clone().unwrap_or_else(|| {
        DeepResearchSearchToolsKey::resolve(&config)
            .into_names(|| request.tools.tools_with_role(ToolRole::WebSearch))
    });
    let fetch_tools = request.launch.fetch_tools.clone().unwrap_or_else(|| {
        DeepResearchFetchToolsKey::resolve(&config)
            .into_names(|| request.tools.tools_with_role(ToolRole::WebFetch))
    });

    let run_id = request
        .launch
        .resume
        .clone()
        .unwrap_or_else(|| generate_run_id(request.now));
    let run_lock = lock_deep_research_run(&request.workspace_root, &run_id)?;
    let (database, run_record) = if request.launch.resume.is_some() {
        match resume_existing_run(request, &run_id).await? {
            ResumeRunState::AlreadyCompleted(outcome) => {
                return Ok(LaunchResolution::AlreadyCompleted(outcome));
            }
            ResumeRunState::Running(db, existing) => (db, existing),
        }
    } else {
        create_fresh_run(request, &config, run_id).await?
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

    Ok(LaunchResolution::Ready {
        run_lock,
        run: Box::new(BootstrappedRun {
            database,
            run_record,
            provider,
            model,
            thinking,
            profile,
            search_tools,
            fetch_tools,
        }),
    })
}

enum ResumeRunState {
    AlreadyCompleted(DeepResearchOutcome),
    Running(DeepResearchDatabase, DeepResearchRunRecord),
}

async fn resume_existing_run(
    request: &DeepResearchRunRequest<'_>,
    run_id: &DeepResearchRunId,
) -> Result<ResumeRunState, DeepResearchError> {
    let Some(db) = open_existing_deep_research_database(&request.workspace_root, run_id).await?
    else {
        return Err(DeepResearchError::RunNotFound {
            run_id: run_id.as_str().to_owned(),
        });
    };
    let store = DeepResearchStore::new(&db);
    let Some(mut existing) = store.run().await? else {
        return Err(DeepResearchError::RunNotFound {
            run_id: run_id.as_str().to_owned(),
        });
    };
    if existing.state == DeepResearchRunState::Completed {
        return Ok(ResumeRunState::AlreadyCompleted(
            build_completed_outcome(&store, &existing).await?,
        ));
    }
    existing.state = DeepResearchRunState::Running;
    existing.stop_reason = None;
    existing.failure_reason = None;
    existing.updated_at = request.now;
    existing.ended_at = None;
    store.update_run(&existing).await?;
    Ok(ResumeRunState::Running(db, existing))
}

async fn create_fresh_run(
    request: &DeepResearchRunRequest<'_>,
    config: &Configuration,
    run_id: DeepResearchRunId,
) -> Result<(DeepResearchDatabase, DeepResearchRunRecord), DeepResearchError> {
    let question = request
        .launch
        .question
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| DeepResearchError::ModelResponse {
            stage: "launch".to_owned(),
            detail: t!(crate::deep_research::strings::LAUNCH_QUESTION_EMPTY).to_string(),
        })?
        .to_owned();
    let depth = request
        .launch
        .depth
        .unwrap_or_else(|| DeepResearchDefaultDepthKey::resolve(config));
    let profile = DepthProfile::for_depth(depth);
    let parallel = request
        .launch
        .parallel
        .unwrap_or_else(|| DeepResearchParallelKey::resolve(config));
    let token_budget = request.launch.token_budget.unwrap_or(profile.token_budget);
    let db = open_deep_research_database(&request.workspace_root, &run_id).await?;
    let store = DeepResearchStore::new(&db);
    let record = DeepResearchRunRecord {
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
        state: DeepResearchRunState::Running,
        stop_reason: None,
        failure_reason: None,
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
    Ok((db, record))
}

fn resolve_provider_and_model(
    request: &DeepResearchRunRequest<'_>,
    config: &Configuration,
) -> Result<(Arc<dyn Provider>, String), DeepResearchError> {
    if let Some(reference) = DeepResearchModelKey::resolve(config)
        && let Some(factory) = &request.provider_factory
    {
        let resolved =
            factory
                .resolve(&reference)
                .map_err(|error| DeepResearchError::ModelResolution {
                    detail: error.to_string(),
                })?;
        return Ok((resolved.provider, reference.as_str().to_owned()));
    }
    Ok((Arc::clone(&request.provider), request.model.clone()))
}
