use rust_i18n::t;

use crate::{provider::RetryPatience, session_events::SessionEvent};

use crate::tools::approval::{
    child_policy::ToolPolicy,
    gate::ApprovalGate,
    grant_key::GrantRecord,
    mode::ApprovalMode,
    mode_transform::{self, VerdictEffect},
    prepare,
    prompt_flow::PromptRequest,
    review_loop,
    reviewer::ReviewRequest,
    strings::{REVIEWER_BROKEN, REVIEWER_DID_NOT_ANSWER},
    verdict::{AllowBasis, AuditVerdict, Decision, Verdict, VerdictKind},
};

enum ReviewStatus {
    Cancelled,
    Failed(String),
    Verdict(Verdict),
}

impl ApprovalGate {
    pub(in crate::tools::approval) async fn decide_by_review(
        &self,
        request: PromptRequest<'_>,
        grants: &[GrantRecord],
        mode: ApprovalMode,
        harness_state_write: bool,
    ) -> Decision {
        let effect = |verdict| self.verdict_effect(&request, mode, harness_state_write, verdict);
        if effect(VerdictKind::Allow) == effect(VerdictKind::Ask) {
            let basis = AllowBasis::ModeAllow { mode };
            return self
                .run_or_ask(effect(VerdictKind::Ask), basis, request)
                .await;
        }
        match self.review(&request, grants).await {
            ReviewStatus::Cancelled => {
                self.deny_unavailable(request.call_entry, request.action, request.now)
                    .await
            }
            ReviewStatus::Failed(error) if self.is_headless() => {
                self.deny(
                    request.call_entry,
                    request.action,
                    AuditVerdict::Unavailable,
                    t!(REVIEWER_BROKEN, error = error).to_string(),
                    request.now,
                )
                .await
            }
            ReviewStatus::Failed(error) => {
                let reason = t!(REVIEWER_DID_NOT_ANSWER, error = error);
                self.ask_user(PromptRequest {
                    reason: &reason,
                    ..request
                })
                .await
            }
            ReviewStatus::Verdict(verdict) => {
                let effect = effect(verdict.kind());
                let reviewed = PromptRequest {
                    verdict: Some(verdict.kind()),
                    reason: verdict.reason(),
                    ..request
                };
                self.run_or_ask(effect, AllowBasis::ReviewerAllow, reviewed)
                    .await
            }
        }
    }

    async fn run_or_ask(
        &self,
        effect: VerdictEffect,
        basis: AllowBasis,
        request: PromptRequest<'_>,
    ) -> Decision {
        match effect {
            VerdictEffect::Run => {
                self.allow(
                    request.call_entry,
                    request.action,
                    basis,
                    Some(request.reason),
                    request.now,
                )
                .await
            }
            VerdictEffect::AskUser => self.ask_user(request).await,
        }
    }

    fn is_headless(&self) -> bool {
        matches!(self.policy, ToolPolicy::Headless { .. })
    }

    fn verdict_effect(
        &self,
        request: &PromptRequest<'_>,
        mode: ApprovalMode,
        harness_state_write: bool,
        verdict: VerdictKind,
    ) -> VerdictEffect {
        match self.policy {
            ToolPolicy::Headless { allow_mutations } => prepare::headless_verdict_effect(
                request.action,
                request.prepared,
                harness_state_write,
                verdict,
                allow_mutations,
                &self.workspace_root,
            ),
            _ => mode_transform::verdict_effect(mode, request.action, harness_state_write, verdict),
        }
    }

    async fn review(&self, request: &PromptRequest<'_>, grants: &[GrantRecord]) -> ReviewStatus {
        let review_request = ReviewRequest {
            action: request.action,
            working_directory: &request.prepared.working_directory,
            grants,
            recent_paths: &[],
            recent_hosts: &[],
            patience: if self.is_headless() {
                RetryPatience::Outage
            } else {
                RetryPatience::Brief
            },
            on_pause: &|pause| self.events.emit(SessionEvent::RequestPaused(pause)),
            cancel: request.cancel,
        };
        tokio::select! {
            biased;
            _ = request.cancel.cancelled() => ReviewStatus::Cancelled,
            verdict = review_loop::review(
                self.reviewer.as_ref(),
                &self.configuration,
                &self.debug_log,
                &review_request,
                request.now,
            ) => match verdict {
                Ok(verdict) => ReviewStatus::Verdict(verdict),
                Err(error) => ReviewStatus::Failed(error.to_string()),
            },
        }
    }
}
