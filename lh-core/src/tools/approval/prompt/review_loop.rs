use std::time::Instant;

use crate::{configuration::SharedConfiguration, provider::ModelRequestRecord};

use crate::tools::approval::{
    reviewer::{ReviewError, ReviewRequest, Reviewer},
    reviewer_keys::ReviewerModelKey,
    verdict::Verdict,
};

pub(in crate::tools::approval) async fn review(
    reviewer: &dyn Reviewer,
    configuration: &SharedConfiguration,
    session_id: &str,
    request: &ReviewRequest<'_>,
) -> Result<Verdict, ReviewError> {
    let model = ReviewerModelKey::resolve_with_fallback(&configuration.get()).map_or_else(
        || "unavailable".to_owned(),
        |reference| reference.as_str().to_owned(),
    );
    let mut asked_again = false;
    loop {
        let started = Instant::now();
        let answer = reviewer.review(request).await;
        let record = ModelRequestRecord {
            purpose: "reviewer",
            model: &model,
            session_id,
            duration: started.elapsed(),
        };
        match answer {
            Ok(verdict) => {
                record.succeeded();
                return Ok(verdict);
            }
            Err(error) => {
                match &error {
                    ReviewError::NotConfigured => record.failed_without_kind("no reviewer"),
                    ReviewError::RequestFailed(error) => record.failed(error),
                    ReviewError::UnreadableAnswer(_) => {
                        record.failed_without_kind("unreadable answer");
                    }
                }
                if asked_again || !matches!(error, ReviewError::UnreadableAnswer(_)) {
                    return Err(error);
                }
                asked_again = true;
            }
        }
    }
}
