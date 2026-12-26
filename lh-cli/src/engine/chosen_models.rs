use std::sync::Arc;

use lh_core::api::{
    config::{Configuration, ConfigurationKey as _},
    models::{
        ModelEntry, ModelRequest, ModelResponse, ModelStreamEvent, Provider, ProviderError,
        ProviderFactory,
    },
    session::{SessionRunner, TurnLoopError},
    tools::{ApplyModelKey, ModelReviewer, ReviewerEffortKey, ReviewerModelKey},
};
use tokio::sync::mpsc::UnboundedSender;
use tokio_util::sync::CancellationToken;

use super::now_ms;

pub struct UnavailableProvider {
    pub reason: String,
}

#[async_trait::async_trait]
impl Provider for UnavailableProvider {
    async fn find_model(&self, _model_id: &str) -> Option<ModelEntry> {
        None
    }

    async fn complete_stream(
        &self,
        _request: &ModelRequest,
        _events: UnboundedSender<ModelStreamEvent>,
        _cancel: CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        Err(ProviderError::authentication("lh", self.reason.clone()))
    }
}

pub struct SideModels {
    pub reviewer: Arc<ModelReviewer>,
    pub reviewer_follows_main: bool,
    pub apply: Option<(Arc<dyn Provider>, String)>,
    pub problems: Vec<String>,
}

impl SideModels {
    pub fn choose(
        factory: &ProviderFactory,
        configuration: &Configuration,
        main_provider: &Arc<dyn Provider>,
        main_model: &str,
    ) -> Self {
        let mut problems = Vec::new();
        let configured_reviewer = ReviewerModelKey::resolve(configuration);
        let reviewer_follows_main = configured_reviewer.is_none();
        let (reviewer_provider, reviewer_model) = match configured_reviewer {
            None => (Arc::clone(main_provider), main_model.to_owned()),
            Some(reference) => {
                let provider = match factory.resolve(&reference) {
                    Ok(resolved) => resolved.provider,
                    Err(error) => {
                        let reason = problem_of(ReviewerModelKey::NAME, &error);
                        problems.push(reason.clone());
                        Arc::new(UnavailableProvider { reason })
                    }
                };
                (provider, reference.as_str().to_owned())
            }
        };
        let apply = ApplyModelKey::resolve(configuration).and_then(|reference| {
            factory
                .resolve(&reference)
                .map(|resolved| (resolved.provider, reference.as_str().to_owned()))
                .map_err(|error| problems.push(problem_of(ApplyModelKey::NAME, &error)))
                .ok()
        });
        let effort = ReviewerEffortKey::resolve(configuration).as_f64();
        Self {
            reviewer: Arc::new(ModelReviewer::new(
                reviewer_provider,
                reviewer_model,
                effort,
            )),
            reviewer_follows_main,
            apply,
            problems,
        }
    }
}

fn problem_of(setting: &str, error: &impl std::fmt::Display) -> String {
    rust_i18n::t!(
        "app.side_model_unavailable",
        setting = setting,
        error = error.to_string()
    )
    .to_string()
}

pub async fn switch_model(
    runner: &SessionRunner,
    reviewer: Option<&ModelReviewer>,
    provider: Arc<dyn Provider>,
    model: &str,
) -> Result<(), TurnLoopError> {
    runner.set_model(model, now_ms()).await?;
    if let Some(reviewer) = reviewer {
        reviewer.set_provider(Arc::clone(&provider));
        reviewer.set_model(model);
    }
    runner.set_provider(provider);
    Ok(())
}
