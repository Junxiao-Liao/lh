use rust_i18n::t;
use std::sync::{Arc, RwLock};

use crate::provider::{ModelMessage, ModelRequest, Provider, complete_answer};

use crate::tools::approval::{
    review_prompt,
    reviewer::{ReviewError, ReviewRequest, Reviewer},
    verdict::Verdict,
};

pub struct ModelReviewer {
    provider: RwLock<Arc<dyn Provider>>,
    model: RwLock<String>,
    thinking: f64,
}

impl ModelReviewer {
    pub fn new(provider: Arc<dyn Provider>, model: impl Into<String>, thinking: f64) -> Self {
        Self {
            provider: RwLock::new(provider),
            model: RwLock::new(model.into()),
            thinking,
        }
    }

    pub fn set_provider(&self, provider: Arc<dyn Provider>) {
        *self
            .provider
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = provider;
    }

    pub fn set_model(&self, model: impl Into<String>) {
        *self
            .model
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = model.into();
    }

    fn snapshot(&self) -> (Arc<dyn Provider>, String) {
        let provider = Arc::clone(
            &self
                .provider
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        let model = self
            .model
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        (provider, model)
    }
}

#[async_trait::async_trait]
impl Reviewer for ModelReviewer {
    async fn review(&self, request: &ReviewRequest<'_>) -> Result<Verdict, ReviewError> {
        let prompt = review_prompt::render(request);
        let (provider, model) = self.snapshot();
        let model_request = ModelRequest {
            model,
            system: Vec::new(),
            messages: vec![ModelMessage::User { text: prompt }],
            tools: Vec::new(),
            thinking: self.thinking,
            patience: request.patience,
            ..Default::default()
        };
        let response = complete_answer(
            provider.as_ref(),
            &model_request,
            request.on_pause,
            request.cancel.clone(),
        )
        .await
        .map_err(|error| ReviewError::RequestFailed(error.to_string()))?;
        let text = response.text.ok_or_else(|| {
            ReviewError::UnreadableAnswer(
                t!(crate::tools::approval::strings::REVIEWER_NO_TEXT).to_string(),
            )
        })?;
        review_prompt::parse(&text)
    }
}
