use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use rust_i18n::t;

use crate::{
    entry_tree::EntryOrdinal,
    store::{SessionDatabase, TimestampMs},
};

use super::{
    action::{Action, ExecutionLocation},
    answerer::{Answer, Answerer, ApprovalPrompt, UnavailableAnswerer},
    approver::Approver,
    command_tokens::{self, CommandTokens},
    decisions::{ApprovalDecisions, NewApprovalDecision},
    grant_key::{self, GrantKey, GrantKeyError, GrantRecord},
    grant_matching,
    grants::{ProjectGrantStore, SessionGrants},
    path_resolution,
    path_scope::is_within,
    policy::{self, GateOutcome, PolicyDecision},
    reviewer::{FailClosedReviewer, ReviewRequest, Reviewer},
    static_gate,
    strings::{
        ANSWER_UNAVAILABLE, AUDIT_UNAVAILABLE, GRANT_STORE_UNAVAILABLE, GRANT_UNAVAILABLE,
        REJECTED_WITH_REASON, REVIEW_UNAVAILABLE,
    },
    verdict::{
        AllowBasis, AuditOutcome, AuditVerdict, Decision, GrantScope, StoredGrantScope, Verdict,
        VerdictKind,
    },
};

pub struct ApprovalGate {
    workspace_root: PathBuf,
    project_grants: ProjectGrantStore,
    session_grants: SessionGrants,
    decisions: ApprovalDecisions,
    reviewer: Arc<dyn Reviewer>,
    answerer: Arc<dyn Answerer>,
    location: ExecutionLocation,
}

impl ApprovalGate {
    pub fn new(
        workspace_root: &Path,
        database: &SessionDatabase,
        project_grants: ProjectGrantStore,
    ) -> Self {
        let workspace_root = path_resolution::canonicalize_or_keep(workspace_root);
        Self {
            project_grants,
            session_grants: SessionGrants::new(database),
            decisions: ApprovalDecisions::new(database),
            workspace_root,
            reviewer: Arc::new(FailClosedReviewer),
            answerer: Arc::new(UnavailableAnswerer),
            location: ExecutionLocation::Host,
        }
    }

    pub fn with_reviewer(mut self, reviewer: Arc<dyn Reviewer>) -> Self {
        self.reviewer = reviewer;
        self
    }

    pub fn with_answerer(mut self, answerer: Arc<dyn Answerer>) -> Self {
        self.answerer = answerer;
        self
    }

    /// Where the gated actions will run. The bundled release sets `Sandbox`;
    /// it also restricts harness-state writes to once/session scopes.
    pub fn with_location(mut self, location: ExecutionLocation) -> Self {
        self.location = location;
        self
    }

    pub fn approver(&self) -> Approver<'_> {
        Approver::new(self)
    }

    pub async fn authorize(
        &self,
        action: &Action,
        call_entry: EntryOrdinal,
        now: TimestampMs,
    ) -> Decision {
        let prepared = self.prepare(action);
        if let PolicyDecision::Allow(basis) = policy::evaluate(prepared.gate_outcome, None, None) {
            return self.allow(call_entry, action, basis, None, now).await;
        }
        let grants = match self.load_grants().await {
            Ok(grants) => grants,
            Err(_) => {
                return self
                    .deny(
                        call_entry,
                        action,
                        AuditVerdict::Unavailable,
                        t!(GRANT_STORE_UNAVAILABLE).to_string(),
                        now,
                    )
                    .await;
            }
        };
        let matching = match &prepared.grant_paths {
            GrantPaths::Unresolved => None,
            GrantPaths::Resolved(paths) => grants.iter().find(|grant| {
                grant_matching::matches(
                    &grant.key,
                    action,
                    prepared.tokens.as_ref(),
                    paths,
                    &prepared.working_directory,
                )
            }),
            GrantPaths::NotApplicable => grants.iter().find(|grant| {
                grant_matching::matches(
                    &grant.key,
                    action,
                    prepared.tokens.as_ref(),
                    &[],
                    &prepared.working_directory,
                )
            }),
        };
        if let PolicyDecision::Allow(basis) =
            policy::evaluate(prepared.gate_outcome, matching, None)
        {
            return self.allow(call_entry, action, basis, None, now).await;
        }
        let request = ReviewRequest {
            action,
            working_directory: &prepared.working_directory,
            grants: &grants,
            recent_paths: &[],
            recent_hosts: &[],
        };
        let verdict = match self.reviewer.review(&request).await {
            Ok(verdict) => verdict,
            Err(_) => {
                return self
                    .deny(
                        call_entry,
                        action,
                        AuditVerdict::Unavailable,
                        t!(REVIEW_UNAVAILABLE).to_string(),
                        now,
                    )
                    .await;
            }
        };
        match policy::evaluate(prepared.gate_outcome, None, Some(&verdict)) {
            PolicyDecision::Allow(basis) => {
                self.allow(call_entry, action, basis, Some(verdict.reason()), now)
                    .await
            }
            PolicyDecision::Deny(reason) => {
                self.deny(call_entry, action, AuditVerdict::Malformed, reason, now)
                    .await
            }
            PolicyDecision::AskUser(verdict) => {
                self.ask_user(action, &prepared, &verdict, call_entry, now)
                    .await
            }
        }
    }

    fn prepare(&self, action: &Action) -> PreparedAction {
        match action {
            Action::Command(command) => {
                let working_directory =
                    path_resolution::canonicalize_or_keep(&command.working_directory);
                let tokens = command_tokens::parse(&command.command).ok();
                let gate_outcome = self.static_gate_outcome(tokens.as_ref(), &working_directory);
                let grant_paths = match tokens.as_ref() {
                    Some(tokens) => {
                        let raw_paths = if static_gate::has_rule(tokens) {
                            static_gate::path_arguments(tokens)
                        } else {
                            Some(grant_key::path_arguments(tokens))
                        };
                        let resolved: Option<Vec<PathBuf>> = match raw_paths {
                            Some(raw_paths) => raw_paths
                                .into_iter()
                                .map(|raw| path_resolution::resolve(&working_directory, raw).ok())
                                .collect(),
                            None => None,
                        };
                        match resolved {
                            Some(paths) => GrantPaths::Resolved(paths),
                            None => GrantPaths::Unresolved,
                        }
                    }
                    None => GrantPaths::Unresolved,
                };
                PreparedAction {
                    tokens,
                    working_directory,
                    grant_paths,
                    gate_outcome,
                }
            }
            Action::PathRead(read) => {
                let path = path_resolution::canonicalize_or_keep(&read.path);
                let gate_outcome = if is_within(&self.workspace_root, &path) {
                    GateOutcome::Allowlisted
                } else {
                    GateOutcome::NotAllowlisted
                };
                PreparedAction {
                    tokens: None,
                    working_directory: self.workspace_root.clone(),
                    grant_paths: GrantPaths::NotApplicable,
                    gate_outcome,
                }
            }
            _ => PreparedAction {
                tokens: None,
                working_directory: self.workspace_root.clone(),
                grant_paths: GrantPaths::NotApplicable,
                gate_outcome: GateOutcome::NotAllowlisted,
            },
        }
    }

    fn static_gate_outcome(
        &self,
        tokens: Option<&CommandTokens>,
        working_directory: &Path,
    ) -> GateOutcome {
        let Some(tokens) = tokens else {
            return GateOutcome::NotAllowlisted;
        };
        let Some(raw_paths) = static_gate::path_arguments(tokens) else {
            return GateOutcome::NotAllowlisted;
        };
        let resolved: Option<Vec<PathBuf>> = raw_paths
            .into_iter()
            .map(|raw| path_resolution::resolve(working_directory, raw).ok())
            .collect();
        match resolved {
            Some(paths)
                if paths
                    .iter()
                    .all(|path| is_within(&self.workspace_root, path)) =>
            {
                GateOutcome::Allowlisted
            }
            _ => GateOutcome::NotAllowlisted,
        }
    }

    /// A write under the workspace's `.agents/` in the bundled release. The
    /// guest mounts that tree read-only, so a write needs a reviewed grant and
    /// only once/session scopes are offered.
    fn is_harness_state_write(&self, action: &Action) -> bool {
        if self.location != ExecutionLocation::Sandbox {
            return false;
        }
        match action {
            Action::PathWrite(write) => {
                let agents = crate::project_state::project_agents_directory(&self.workspace_root);
                write.path.starts_with(agents)
            }
            _ => false,
        }
    }

    async fn load_grants(&self) -> Result<Vec<GrantRecord>, StoreFailure> {
        let session_rows = self
            .session_grants
            .grants()
            .await
            .map_err(|_| StoreFailure)?;
        let project_rows = self
            .project_grants
            .grants()
            .await
            .map_err(|_| StoreFailure)?;
        let mut grants = Vec::with_capacity(session_rows.len() + project_rows.len());
        for row in session_rows {
            if let Ok(record) = GrantKey::from_row(&row, StoredGrantScope::Session) {
                grants.push(record);
            }
        }
        for row in project_rows {
            if let Ok(record) = GrantKey::from_row(&row, StoredGrantScope::Project) {
                grants.push(record);
            }
        }
        Ok(grants)
    }

    async fn ask_user(
        &self,
        action: &Action,
        prepared: &PreparedAction,
        verdict: &Verdict,
        call_entry: EntryOrdinal,
        now: TimestampMs,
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
        let scopes: &[GrantScope] = if !grant_key.is_ok() {
            &[GrantScope::Once]
        } else if self.is_harness_state_write(action) {
            // A project-scope row would persist in the very database the guest
            // is asking to write and outlive the review.
            &[GrantScope::Once, GrantScope::Session]
        } else {
            &[GrantScope::Once, GrantScope::Session, GrantScope::Project]
        };
        let prompt = ApprovalPrompt {
            action,
            verdict,
            location: self.location,
            scopes,
            grant_key: grant_key.as_ref().ok(),
        };
        let answer = match self.answerer.decide(&prompt).await {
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
                    StoredGrantScope::Session => self
                        .session_grants
                        .record(&key.columns(), now)
                        .await
                        .map(|_| ())
                        .map_err(|_| ()),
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

    async fn allow(
        &self,
        call_entry: EntryOrdinal,
        action: &Action,
        basis: AllowBasis,
        reason: Option<&str>,
        now: TimestampMs,
    ) -> Decision {
        let record = NewApprovalDecision {
            call_entry,
            action_kind: action.kind().to_owned(),
            resource: action.resource(),
            verdict: basis.audit_verdict().as_str().to_owned(),
            reason: reason.map(str::to_owned),
            outcome: AuditOutcome::Allowed.as_str().to_owned(),
            grant_scope: basis.grant_scope().map(|scope| scope.as_str().to_owned()),
        };
        match self.decisions.record(&record, now).await {
            Ok(_) => Decision::Allowed { basis },
            Err(_) => Decision::Denied {
                reason: t!(AUDIT_UNAVAILABLE).to_string(),
            },
        }
    }

    async fn deny(
        &self,
        call_entry: EntryOrdinal,
        action: &Action,
        verdict: AuditVerdict,
        reason: String,
        now: TimestampMs,
    ) -> Decision {
        let record = NewApprovalDecision {
            call_entry,
            action_kind: action.kind().to_owned(),
            resource: action.resource(),
            verdict: verdict.as_str().to_owned(),
            reason: Some(audit_reason(&reason)),
            outcome: AuditOutcome::Denied.as_str().to_owned(),
            grant_scope: None,
        };
        match self.decisions.record(&record, now).await {
            Ok(_) => Decision::Denied { reason },
            Err(_) => Decision::Denied {
                reason: t!(AUDIT_UNAVAILABLE).to_string(),
            },
        }
    }
}

struct PreparedAction {
    tokens: Option<CommandTokens>,
    working_directory: PathBuf,
    grant_paths: GrantPaths,
    gate_outcome: GateOutcome,
}

enum GrantPaths {
    NotApplicable,
    Resolved(Vec<PathBuf>),
    Unresolved,
}

struct StoreFailure;

fn audit_verdict(verdict: &Verdict) -> AuditVerdict {
    match verdict.kind() {
        VerdictKind::Allow => AuditVerdict::ReviewerAllow,
        VerdictKind::Ask => AuditVerdict::ReviewerAsk,
    }
}

fn audit_reason(reason: &str) -> String {
    reason.chars().take(200).collect()
}
