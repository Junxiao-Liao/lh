use std::sync::{Arc, Mutex};

use lh_core::api::tools::{Action, Answer, AnswerError, Answerer, ApprovalPrompt};
use tokio_util::sync::CancellationToken;

use super::output::{PendingApproval, redact_text};

fn whole_resource(action: &Action) -> String {
    match action {
        Action::Command(command) => command.command.clone(),
        Action::McpToolCall(call) => format!("{} {}", action.resource(), call.arguments),
        _ => action.resource(),
    }
}

#[derive(Clone)]
pub(super) struct HeadlessAnswerer {
    pending: Arc<Mutex<Option<PendingApproval>>>,
    secrets: Arc<Vec<String>>,
}

impl HeadlessAnswerer {
    pub(super) fn new(secrets: Arc<Vec<String>>) -> Self {
        Self {
            pending: Arc::new(Mutex::new(None)),
            secrets,
        }
    }

    pub(super) fn take_pending(&self) -> Option<PendingApproval> {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
    }
}

#[async_trait::async_trait]
impl Answerer for HeadlessAnswerer {
    async fn decide(
        &self,
        prompt: &ApprovalPrompt<'_>,
        _cancel: &CancellationToken,
    ) -> Result<Answer, AnswerError> {
        let recorded = PendingApproval {
            action_kind: prompt.action.kind().to_owned(),
            resource: redact_text(&whole_resource(prompt.action), &self.secrets),
            location: match prompt.location {
                lh_core::api::tools::ExecutionLocation::Host => "host",
                lh_core::api::tools::ExecutionLocation::Sandbox => "sandbox",
            },
            reason: redact_text(prompt.verdict.reason(), &self.secrets),
        };
        *self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(recorded);
        Ok(Answer::Reject)
    }
}
