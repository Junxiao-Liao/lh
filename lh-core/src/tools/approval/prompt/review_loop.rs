use crate::{
    configuration::SharedConfiguration,
    session_debug_log::{CacheOutcome, DebugEventKind, SessionDebugLog},
    store::TimestampMs,
};

use crate::tools::approval::{
    reviewer::{ReviewError, ReviewRequest, Reviewer},
    reviewer_keys::ReviewerModelKey,
    verdict::Verdict,
};

pub(in crate::tools::approval) async fn review(
    reviewer: &dyn Reviewer,
    configuration: &SharedConfiguration,
    debug_log: &SessionDebugLog,
    request: &ReviewRequest<'_>,
    now: TimestampMs,
) -> Result<Verdict, ReviewError> {
    let model = ReviewerModelKey::resolve_with_fallback(&configuration.get()).map_or_else(
        || "unavailable".to_owned(),
        |reference| reference.as_str().to_owned(),
    );
    let mut asked_again = false;
    loop {
        let started = std::time::Instant::now();
        match reviewer.review(request).await {
            Ok(verdict) => {
                debug_log.record(
                    now,
                    DebugEventKind::ProviderRequested {
                        purpose: "reviewer".to_owned(),
                        model,
                        protocol: None,
                        thinking_level: None,
                        duration_ms: started.elapsed().as_millis() as u64,
                        outcome: "completed".to_owned(),
                        uncached_input_tokens: None,
                        cache_read_tokens: None,
                        cache_write_tokens: None,
                        output_tokens: None,
                        reasoning_tokens: None,
                        cache_outcome: CacheOutcome::Unavailable,
                        error_kind: None,
                    },
                );
                return Ok(verdict);
            }
            Err(ReviewError::UnreadableAnswer(message)) if !asked_again => {
                debug_log.record(
                    now,
                    DebugEventKind::Error {
                        operation: "approval_reviewer_retry".to_owned(),
                        context: Some(model.clone()),
                        message,
                    },
                );
                asked_again = true;
            }
            Err(error) => {
                let duration_ms = started.elapsed().as_millis() as u64;
                debug_log.record(
                    now,
                    DebugEventKind::ProviderRequested {
                        purpose: "reviewer".to_owned(),
                        model: model.clone(),
                        protocol: None,
                        thinking_level: None,
                        duration_ms,
                        outcome: "failed".to_owned(),
                        uncached_input_tokens: None,
                        cache_read_tokens: None,
                        cache_write_tokens: None,
                        output_tokens: None,
                        reasoning_tokens: None,
                        cache_outcome: CacheOutcome::Unavailable,
                        error_kind: Some("review_error".to_owned()),
                    },
                );
                debug_log.record(
                    now,
                    DebugEventKind::Error {
                        operation: "approval_reviewer".to_owned(),
                        context: Some(model),
                        message: error.to_string(),
                    },
                );
                return Err(error);
            }
        }
    }
}
