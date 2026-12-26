use std::sync::Arc;

use crate::prompts::prompt_text;
use crate::provider::{DecisionChoice, DecisionModel, DecisionRequest, DecisionResponse};

use crate::tools::approval::{
    review_prompt,
    reviewer::{ReviewError, ReviewRequest, Reviewer},
    verdict::Verdict,
};

const QUESTION: &str = include_str!("../../../../prompts/approval/decision_question.md");
const ALLOW: &str = include_str!("../../../../prompts/approval/decision_allow.md");
const REVIEW: &str = include_str!("../../../../prompts/approval/decision_review.md");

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
            instructions: prompt_text(QUESTION).to_owned(),
            choices: vec![
                DecisionChoice {
                    value: "allow".to_owned(),
                    description: prompt_text(ALLOW).to_owned(),
                },
                DecisionChoice {
                    value: "review".to_owned(),
                    description: prompt_text(REVIEW).to_owned(),
                },
            ],
        };
        let response = self
            .decision
            .decide(&decision_request)
            .await
            .map_err(|error| ReviewError::RequestFailed(error.to_string()))?;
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
