//! The language-model reviewer: renders the limited review context, asks the
//! configured model for an ALLOW/REVIEW verdict and parses it. Any provider
//! failure or unparseable output fails closed.

use std::sync::Arc;

use crate::provider::{ModelMessage, ModelRequest, Provider};

use super::{
    review_prompt,
    reviewer::{ReviewError, ReviewRequest, Reviewer},
    verdict::Verdict,
};

pub struct ModelReviewer {
    provider: Arc<dyn Provider>,
    model: String,
    thinking: f64,
}

impl ModelReviewer {
    pub fn new(provider: Arc<dyn Provider>, model: impl Into<String>, thinking: f64) -> Self {
        Self {
            provider,
            model: model.into(),
            thinking,
        }
    }
}

#[async_trait::async_trait]
impl Reviewer for ModelReviewer {
    async fn review(&self, request: &ReviewRequest<'_>) -> Result<Verdict, ReviewError> {
        let prompt = review_prompt::render(request);
        let model_request = ModelRequest {
            model: self.model.clone(),
            system: Vec::new(),
            messages: vec![ModelMessage::User { text: prompt }],
            tools: Vec::new(),
            thinking: self.thinking,
            ..Default::default()
        };
        let response = self
            .provider
            .complete(&model_request)
            .await
            .map_err(|error| ReviewError::new(error.to_string()))?;
        let text = response
            .text
            .ok_or_else(|| ReviewError::new("the reviewer returned no text"))?;
        review_prompt::parse(&text)
    }
}
