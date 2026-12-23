use rust_i18n::t;
use tokio_util::sync::CancellationToken;

use crate::{entry_tree::EntryOrdinal, store::TimestampMs};

use crate::tools::approval::{
    action::Action,
    answerer::{Answer, ApprovalPrompt},
    audit::audit_verdict,
    gate::ApprovalGate,
    grant_key::{GrantKey, GrantKeyError},
    prepare::{self, GrantPaths, PreparedAction},
    strings::{
        ANSWER_UNAVAILABLE, GRANT_STORE_UNAVAILABLE, GRANT_UNAVAILABLE, REJECTED_WITH_REASON,
    },
    verdict::{AllowBasis, AuditVerdict, Decision, GrantScope, StoredGrantScope, Verdict},
};

impl ApprovalGate {
    pub(in crate::tools::approval) async fn ask_user(
        &self,
        action: &Action,
        prepared: &PreparedAction,
        verdict: &Verdict,
        call_entry: EntryOrdinal,
        now: TimestampMs,
        cancel: &CancellationToken,
    ) -> Decision {
        let grant_key = match &prepared.grant_paths {
            GrantPaths::Unresolved => Err(GrantKeyError::UnresolvedPath),
            GrantPaths::Resolved(paths) => {
                GrantKey::for_action(action, prepared.tokens.as_ref(), paths)
            }
            GrantPaths::NotApplicable => {
                GrantKey::for_action(action, prepared.tokens.as_ref(), &[])
            }
        };
        let scopes: &[GrantScope] = if grant_key.is_err() {
            &[GrantScope::Once]
        } else if prepare::is_harness_state_write(action) {
            &[GrantScope::Once, GrantScope::Session]
        } else if matches!(action, Action::DynamicWorkflowFanout(_)) {
            &[GrantScope::Once, GrantScope::Project]
        } else {
            &[GrantScope::Once, GrantScope::Session, GrantScope::Project]
        };
        let prompt = ApprovalPrompt {
            action,
            verdict,
            location: action.location(),
            scopes,
            grant_key: grant_key.as_ref().ok(),
        };
        let answer = tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(crate::tools::approval::answerer::AnswerError::new(
                t!(ANSWER_UNAVAILABLE).as_ref(),
            )),
            answer = self.answerer.decide(&prompt, cancel) => answer,
        };
        let answer = match answer {
            Ok(answer) => answer,
            Err(_) => {
                return self
                    .deny(
                        call_entry,
                        action,
                        AuditVerdict::Unavailable,
                        t!(ANSWER_UNAVAILABLE).to_string(),
                        now,
                    )
                    .await;
            }
        };
        match answer {
            Answer::Reject => {
                self.deny(
                    call_entry,
                    action,
                    audit_verdict(verdict),
                    t!(REJECTED_WITH_REASON, reason = verdict.reason()).to_string(),
                    now,
                )
                .await
            }
            Answer::Once => {
                self.allow(
                    call_entry,
                    action,
                    AllowBasis::UserGrant {
                        scope: GrantScope::Once,
                        verdict: verdict.kind(),
                    },
                    Some(verdict.reason()),
                    now,
                )
                .await
            }
            Answer::Forever(scope) => {
                let Ok(key) = grant_key else {
                    return self
                        .deny(
                            call_entry,
                            action,
                            AuditVerdict::Unavailable,
                            t!(GRANT_UNAVAILABLE).to_string(),
                            now,
                        )
                        .await;
                };
                if !scopes.contains(&scope.grant_scope()) {
                    return self
                        .deny(
                            call_entry,
                            action,
                            AuditVerdict::Unavailable,
                            t!(ANSWER_UNAVAILABLE).to_string(),
                            now,
                        )
                        .await;
                }
                let stored: Result<(), ()> = match scope {
                    StoredGrantScope::Session => {
                        let result = self
                            .session_grants
                            .record(&key.columns(), now)
                            .await
                            .map(|_| ())
                            .map_err(|_| ());
                        if result.is_ok() {
                            self.invalidate_session_grants_cache().await;
                        }
                        result
                    }
                    StoredGrantScope::Project => self
                        .project_grants
                        .record(&key.columns(), now)
                        .await
                        .map(|_| ())
                        .map_err(|_| ()),
                };
                match stored {
                    Ok(()) => {
                        self.allow(
                            call_entry,
                            action,
                            AllowBasis::UserGrant {
                                scope: scope.grant_scope(),
                                verdict: verdict.kind(),
                            },
                            Some(verdict.reason()),
                            now,
                        )
                        .await
                    }
                    Err(_) => {
                        self.deny(
                            call_entry,
                            action,
                            AuditVerdict::Unavailable,
                            t!(GRANT_STORE_UNAVAILABLE).to_string(),
                            now,
                        )
                        .await
                    }
                }
            }
        }
    }
}
