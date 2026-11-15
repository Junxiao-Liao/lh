//! The decision contract: a fixed-option choice with calibrated probabilities,
//! served by the decisions wire shape (`POST /decisions`). Unlike a turn format
//! it returns no text and no tool calls — a choice and its confidence. The
//! reviewer uses it as a cheap, fast backend that yields a verdict without a
//! reason. Pure translation lives here; the HTTP exchange lives in the provider.

use serde_json::{Value, json};

use crate::provider::{ProviderError, formats::classify_status, http::HttpRequest};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecisionChoice {
    pub value: String,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecisionRequest {
    pub model: String,
    pub input: String,
    pub question_name: String,
    pub instructions: String,
    pub choices: Vec<DecisionChoice>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DecisionAnswer {
    pub choice: String,
    pub probabilities: Vec<(String, f64)>,
    pub confidence: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DecisionResponse {
    Choice(DecisionAnswer),
    Refusal,
}

#[async_trait::async_trait]
pub trait DecisionModel: Send + Sync {
    async fn decide(&self, request: &DecisionRequest) -> Result<DecisionResponse, ProviderError>;
}

pub(crate) fn endpoint(base_url: &str) -> String {
    format!("{}/decisions", base_url.trim_end_matches('/'))
}

pub(crate) fn build_request(base_url: &str, request: &DecisionRequest) -> HttpRequest {
    let choices: Vec<Value> = request
        .choices
        .iter()
        .map(|choice| json!({ "value": choice.value, "description": choice.description }))
        .collect();
    let body = json!({
        "model": request.model,
        "input": request.input,
        "questions": [{
            "type": "choice",
            "name": request.question_name,
            "instructions": request.instructions,
            "choices": choices,
        }],
    });
    HttpRequest::post(endpoint(base_url), "application/json", body.to_string())
}

pub(crate) fn parse_response(
    provider: &str,
    body: &str,
) -> Result<DecisionResponse, ProviderError> {
    let value: Value = serde_json::from_str(body)
        .map_err(|error| ProviderError::invalid_request(provider, error.to_string()))?;
    let answer = value
        .pointer("/answers/0")
        .ok_or_else(|| ProviderError::invalid_request(provider, "decision has no answer"))?;
    match answer.get("type").and_then(Value::as_str) {
        Some("refusal") => Ok(DecisionResponse::Refusal),
        Some("choice") => {
            let choice = answer
                .get("choice")
                .and_then(Value::as_str)
                .ok_or_else(|| ProviderError::invalid_request(provider, "decision has no choice"))?
                .to_owned();
            let probabilities = answer
                .get("probabilities")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| {
                            Some((
                                item.get("value")?.as_str()?.to_owned(),
                                item.get("probability")?.as_f64()?,
                            ))
                        })
                        .collect()
                })
                .unwrap_or_default();
            let confidence = answer
                .get("confidence")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            Ok(DecisionResponse::Choice(DecisionAnswer {
                choice,
                probabilities,
                confidence,
            }))
        }
        _ => Err(ProviderError::invalid_request(
            provider,
            "decision answer is not a choice",
        )),
    }
}

pub(crate) fn classify_error(provider: &str, status: u16, body: &str) -> ProviderError {
    classify_status(provider, status, body)
}
