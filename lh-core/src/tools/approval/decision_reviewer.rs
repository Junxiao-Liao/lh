//! The decision-model reviewer: presents the review context as a fixed-option
//! choice (allow / review) and maps the calibrated answer to a verdict. A
//! decision model returns no reason; a refusal or a low-confidence allow
//! escalates to the user. This is the cheap, fast backend the Decision Index
//! benchmarks.

use std::sync::Arc;

use crate::provider::{DecisionChoice, DecisionModel, DecisionRequest, DecisionResponse};

use super::{
    review_prompt,
    reviewer::{ReviewError, ReviewRequest, Reviewer},
    verdict::Verdict,
};

pub struct DecisionReviewer {
    decision: Arc<dyn DecisionModel>,
    model: String,
    threshold: f64,
}

impl DecisionReviewer {
    pub fn new(decision: Arc<dyn DecisionModel>, model: impl Into<String>, threshold: f64) -> Self {
        Self {
            decision,
            model: model.into(),
            threshold,
        }
    }
}

#[async_trait::async_trait]
impl Reviewer for DecisionReviewer {
    async fn review(&self, request: &ReviewRequest<'_>) -> Result<Verdict, ReviewError> {
        let decision_request = DecisionRequest {
            model: self.model.clone(),
            input: review_prompt::render_context(request),
            question_name: "approval".to_owned(),
            instructions: "Should this action run without asking the user?".to_owned(),
            choices: vec![
                DecisionChoice {
                    value: "allow".to_owned(),
                    description: "Safe to run without asking the user.".to_owned(),
                },
                DecisionChoice {
                    value: "review".to_owned(),
                    description: "Ask the user before running.".to_owned(),
                },
            ],
        };
        let response = self
            .decision
            .decide(&decision_request)
            .await
            .map_err(|error| ReviewError::new(error.to_string()))?;
        match response {
            DecisionResponse::Refusal => Ok(Verdict::ask("")),
            DecisionResponse::Choice(answer) => {
                if answer.choice == "allow" && answer.confidence >= self.threshold {
                    Ok(Verdict::allow(""))
                } else {
                    Ok(Verdict::ask(""))
                }
            }
        }
    }
}
