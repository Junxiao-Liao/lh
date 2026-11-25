//! Both reviewer backends implement the same Reviewer trait: the language model
//! parses an ALLOW/REVIEW verdict and fails closed on error or garbage; the
//! decision model maps a calibrated choice to a verdict without a reason.

use std::{path::Path, sync::Arc};

use lh_core::testing::{
    provider::{
        DecisionAnswer, DecisionModel, DecisionRequest, DecisionResponse, ModelRequest,
        ModelResponse, Provider, ProviderError,
    },
    tools::{
        Action, CommandAction, DecisionReviewer, ModelReviewer, ReviewRequest, Reviewer,
        VerdictKind,
    },
};

struct TextProvider(String);

#[async_trait::async_trait]
impl Provider for TextProvider {
    async fn complete(&self, _request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        Ok(ModelResponse {
            text: Some(self.0.clone()),
            tool_calls: Vec::new(),
            usage: None,
            ..ModelResponse::default()
        })
    }
}

struct ErrProvider;

#[async_trait::async_trait]
impl Provider for ErrProvider {
    async fn complete(&self, _request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        Err(ProviderError::outage("stub", "down"))
    }
}

struct StubDecision {
    response: DecisionResponse,
}

#[async_trait::async_trait]
impl DecisionModel for StubDecision {
    async fn decide(&self, _request: &DecisionRequest) -> Result<DecisionResponse, ProviderError> {
        Ok(self.response.clone())
    }
}

fn review_request() -> ReviewRequest<'static> {
    // The action is leaked for the static lifetime of the test helper; the
    // reviewer only reads it.
    let action = Box::leak(Box::new(Action::Command(CommandAction {
        command: "rm -rf /tmp/x".to_owned(),
        working_directory: "/work".into(),
        location: lh_core::ExecutionLocation::Host,
    })));
    ReviewRequest {
        action,
        working_directory: Path::new("/work"),
        grants: &[],
        recent_paths: &[],
        recent_hosts: &[],
    }
}

#[tokio::test]
async fn the_language_reviewer_allows_and_escalates() {
    let request = review_request();
    let allow = ModelReviewer::new(
        Arc::new(TextProvider("ALLOW\nread-only".to_owned())),
        "m",
        0.0,
    );
    let verdict = allow.review(&request).await.unwrap();
    assert_eq!(verdict.kind(), VerdictKind::Allow);
    assert_eq!(verdict.reason(), "read-only");

    let escalate = ModelReviewer::new(Arc::new(TextProvider("REVIEW".to_owned())), "m", 0.0);
    let verdict = escalate.review(&request).await.unwrap();
    assert_eq!(verdict.kind(), VerdictKind::Ask);
    assert_eq!(verdict.reason(), "");
}

#[tokio::test]
async fn the_language_reviewer_fails_closed() {
    let request = review_request();
    let erroring = ModelReviewer::new(Arc::new(ErrProvider), "m", 0.0);
    assert!(erroring.review(&request).await.is_err());

    let garbage = ModelReviewer::new(Arc::new(TextProvider("maybe".to_owned())), "m", 0.0);
    assert!(garbage.review(&request).await.is_err());

    let empty = ModelReviewer::new(Arc::new(TextProvider(String::new())), "m", 0.0);
    assert!(empty.review(&request).await.is_err());
}

#[tokio::test]
async fn the_decision_reviewer_maps_choice_and_confidence() {
    let request = review_request();
    let choice = |value: &str, confidence: f64| {
        DecisionResponse::Choice(DecisionAnswer {
            choice: value.to_owned(),
            probabilities: Vec::new(),
            confidence,
        })
    };

    let allow = DecisionReviewer::new(
        Arc::new(StubDecision {
            response: choice("allow", 0.95),
        }),
        "gpt-6-luna",
        0.5,
    );
    let verdict = allow.review(&request).await.unwrap();
    assert_eq!(verdict.kind(), VerdictKind::Allow);
    assert_eq!(verdict.reason(), "");

    let low_confidence = DecisionReviewer::new(
        Arc::new(StubDecision {
            response: choice("allow", 0.2),
        }),
        "gpt-6-luna",
        0.5,
    );
    assert_eq!(
        low_confidence.review(&request).await.unwrap().kind(),
        VerdictKind::Ask
    );

    let review = DecisionReviewer::new(
        Arc::new(StubDecision {
            response: choice("review", 0.9),
        }),
        "gpt-6-luna",
        0.5,
    );
    assert_eq!(
        review.review(&request).await.unwrap().kind(),
        VerdictKind::Ask
    );

    let refusal = DecisionReviewer::new(
        Arc::new(StubDecision {
            response: DecisionResponse::Refusal,
        }),
        "gpt-6-luna",
        0.5,
    );
    assert_eq!(
        refusal.review(&request).await.unwrap().kind(),
        VerdictKind::Ask
    );
}
