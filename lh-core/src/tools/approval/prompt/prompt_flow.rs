use std::time::{Duration, Instant};

use rust_i18n::t;
use tokio_util::sync::CancellationToken;

use crate::{entry_tree::EntryOrdinal, store::TimestampMs};

use crate::tools::approval::{
    action::Action,
    answerer::{Answer, ApprovalPrompt},
    gate::ApprovalGate,
    grant_key::{GrantKey, GrantKeyError},
    prepare::{self, GrantPaths, PreparedAction},
    strings::{ANSWER_UNAVAILABLE, GRANT_STORE_UNAVAILABLE, GRANT_UNAVAILABLE, REJECTED_BY_USER},
    verdict::{AllowBasis, AuditVerdict, Decision, GrantScope, StoredGrantScope, VerdictKind},
};

pub(in crate::tools::approval) struct PromptRequest<'a> {
    pub action: &'a Action,
    pub prepared: &'a PreparedAction,
    pub verdict: Option<VerdictKind>,
    pub reason: &'a str,
    pub grants_apply: bool,
    pub call_entry: EntryOrdinal,
    pub now: TimestampMs,
    pub cancel: &'a CancellationToken,
}

impl ApprovalGate {
    pub(in crate::tools::approval) async fn ask_user(
        &self,
        request: PromptRequest<'_>,
    ) -> Decision {
        let grant_key = resolve_grant_key(request.action, request.prepared);
        let scopes = available_scopes(request.action, request.grants_apply && grant_key.is_ok());
        let prompt = ApprovalPrompt {
            action: request.action,
            reason: request.reason,
            location: request.action.location(),
            scopes,
            grant_key: grant_key.as_ref().ok(),
        };
        let asked_at = Instant::now();
        let answer = tokio::select! {
            biased;
            _ = request.cancel.cancelled() => Err(crate::tools::approval::answerer::AnswerError::new(
                t!(ANSWER_UNAVAILABLE).as_ref(),
            )),
            answer = self.answerer.decide(&prompt, request.cancel) => answer,
        };
        self.add_user_wait(request.call_entry, asked_at.elapsed());
        let Ok(answer) = answer else {
            return self
                .deny(
                    request.call_entry,
                    request.action,
                    AuditVerdict::Unavailable,
                    t!(ANSWER_UNAVAILABLE).to_string(),
                    request.now,
                )
                .await;
        };
        match answer {
            Answer::Reject => {
                self.deny(
                    request.call_entry,
                    request.action,
                    AuditVerdict::of_reviewer(request.verdict),
                    t!(REJECTED_BY_USER).to_string(),
                    request.now,
                )
                .await
            }
            Answer::Once => {
                self.allow(
                    request.call_entry,
                    request.action,
                    AllowBasis::UserGrant {
                        scope: GrantScope::Once,
                        verdict: request.verdict,
                    },
                    Some(request.reason),
                    request.now,
                )
                .await
            }
            Answer::Forever(scope) => self.grant_forever(&request, grant_key, scopes, scope).await,
        }
    }

    pub(in crate::tools::approval) fn add_user_wait(
        &self,
        call_entry: EntryOrdinal,
        waited: Duration,
    ) {
        *self
            .user_waits
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .entry(call_entry)
            .or_default() += waited;
    }

    pub(crate) fn take_user_wait(&self, call_entry: EntryOrdinal) -> Duration {
        self.user_waits
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&call_entry)
            .unwrap_or_default()
    }

    async fn grant_forever(
        &self,
        request: &PromptRequest<'_>,
        grant_key: Result<GrantKey, GrantKeyError>,
        scopes: &[GrantScope],
        scope: StoredGrantScope,
    ) -> Decision {
        let Ok(key) = grant_key else {
            return self
                .deny(
                    request.call_entry,
                    request.action,
                    AuditVerdict::Unavailable,
                    t!(GRANT_UNAVAILABLE).to_string(),
                    request.now,
                )
                .await;
        };
        if !scopes.contains(&scope.grant_scope()) {
            return self
                .deny(
                    request.call_entry,
                    request.action,
                    AuditVerdict::Unavailable,
                    t!(ANSWER_UNAVAILABLE).to_string(),
                    request.now,
                )
                .await;
        }
        match self.store_grant(&key, scope, request.now).await {
            Ok(()) => {
                self.allow(
                    request.call_entry,
                    request.action,
                    AllowBasis::UserGrant {
                        scope: scope.grant_scope(),
                        verdict: request.verdict,
                    },
                    Some(request.reason),
                    request.now,
                )
                .await
            }
            Err(()) => {
                self.deny(
                    request.call_entry,
                    request.action,
                    AuditVerdict::Unavailable,
                    t!(GRANT_STORE_UNAVAILABLE).to_string(),
                    request.now,
                )
                .await
            }
        }
    }

    async fn store_grant(
        &self,
        key: &GrantKey,
        scope: StoredGrantScope,
        now: TimestampMs,
    ) -> Result<(), ()> {
        match scope {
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
        }
    }
}

fn resolve_grant_key(
    action: &Action,
    prepared: &PreparedAction,
) -> Result<GrantKey, GrantKeyError> {
    match &prepared.grant_paths {
        GrantPaths::Unresolved => match action {
            Action::Command(command) => Ok(GrantKey::CommandText {
                command: command.command.clone(),
                directory: prepared.working_directory.clone(),
            }),
            _ => Err(GrantKeyError::UnresolvedPath),
        },
        GrantPaths::Resolved(paths) => {
            GrantKey::for_action(action, prepared.tokens.as_ref(), paths)
        }
        GrantPaths::NotApplicable => GrantKey::for_action(action, prepared.tokens.as_ref(), &[]),
    }
}

fn available_scopes(action: &Action, can_be_remembered: bool) -> &'static [GrantScope] {
    if !can_be_remembered {
        &[GrantScope::Once]
    } else if prepare::is_harness_state_write(action) {
        &[GrantScope::Once, GrantScope::Session]
    } else if matches!(action, Action::DynamicWorkflowFanout(_)) {
        &[GrantScope::Once, GrantScope::Project]
    } else {
        &[GrantScope::Once, GrantScope::Session, GrantScope::Project]
    }
}
