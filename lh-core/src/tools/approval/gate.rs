use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use rust_i18n::t;

use crate::{
    configuration::{Configuration, SharedConfiguration},
    entry_tree::EntryOrdinal,
    session_debug_log::{CacheOutcome, DebugEventKind, SessionDebugLog},
    store::{SessionDatabase, TimestampMs},
};

use super::{
    action::{Action, ExecutionLocation},
    child_policy::{self, ToolPolicy},
    answerer::{Answer, Answerer, ApprovalPrompt, UnavailableAnswerer},
    approver::Approver,
    command_tokens::{self, CommandTokens},
    decisions::{ApprovalDecisions, NewApprovalDecision},
    grant_key::{self, GrantKey, GrantKeyError, GrantRecord},
    grant_matching,
    grants::{ProjectGrantStore, SessionGrants},
    mode::{ApprovalMode, ApprovalModeKey},
    mode_transform::{self, Coverage, VerdictEffect},
    path_resolution,
    path_scope::is_within,
    policy::{self, GateOutcome, PolicyDecision},
    review_retry,
    reviewer::{FailClosedReviewer, ReviewRequest, Reviewer},
    reviewer_keys::ReviewerModelKey,
    shell_kind::ShellKind,
    static_gate,
    strings::{
        ANSWER_UNAVAILABLE, AUDIT_UNAVAILABLE, GRANT_STORE_UNAVAILABLE, GRANT_UNAVAILABLE,
        REJECTED_WITH_REASON, REVIEWER_BROKEN, YOLO_AUDIT_LOST,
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
    configuration: SharedConfiguration,
    policy: ToolPolicy,
    notices: Mutex<Vec<String>>,
    debug_log: Arc<SessionDebugLog>,
    last_mode: Mutex<ApprovalMode>,
    shell: ShellKind,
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
            configuration: SharedConfiguration::new(Configuration::default()),
            policy: ToolPolicy::Normal,
            notices: Mutex::new(Vec::new()),
            debug_log: SessionDebugLog::noop(),
            last_mode: Mutex::new(ApprovalMode::Manual),
            shell: ShellKind::current(),
        }
    }

    pub fn with_shell(mut self, shell: ShellKind) -> Self {
        self.shell = shell;
        self
    }

    pub fn with_reviewer(mut self, reviewer: Arc<dyn Reviewer>) -> Self {
        self.reviewer = reviewer;
        self
    }

    pub fn with_answerer(mut self, answerer: Arc<dyn Answerer>) -> Self {
        self.answerer = answerer;
        self
    }

    /// The live configuration the gate resolves the permission mode from on
    /// every authorization, so a mode switch applies without reassembly.
    pub fn with_configuration(mut self, configuration: SharedConfiguration) -> Self {
        self.configuration = configuration;
        let current = self.mode();
        *self
            .last_mode
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = current;
        self
    }

    pub fn with_debug_log(mut self, debug_log: Arc<SessionDebugLog>) -> Self {
        self.debug_log = debug_log;
        self
    }

    /// The child tool policy, checked before any mode transform: yolo removes
    /// review, not policy. A child gate is assembled with its explicit policy.
    pub fn with_policy(mut self, policy: ToolPolicy) -> Self {
        self.policy = policy;
        self
    }

    pub fn approver(&self) -> Approver<'_> {
        Approver::new(self)
    }

    /// Take the pending non-blocking notices a yolo run produced (a lost audit
    /// record). The turn loop drains them onto the tool result so the user sees
    /// them; no other mode produces notices here.
    pub fn drain_notices(&self) -> Vec<String> {
        std::mem::take(
            &mut *self
                .notices
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        )
    }

    pub(crate) fn mode(&self) -> ApprovalMode {
        ApprovalModeKey::resolve(&self.configuration.get())
            .resolved_for_variant(cfg!(feature = "sandbox"))
    }

    pub fn observe_mode(&self, source: &str, now: TimestampMs) -> ApprovalMode {
        let current = self.mode();
        let previous = {
            let mut last = self
                .last_mode
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let prev = *last;
            *last = current;
            prev
        };
        if current != previous {
            self.debug_log.record(
                now,
                DebugEventKind::ModeChanged {
                    from: previous.as_str().to_owned(),
                    to: current.as_str().to_owned(),
                    source: source.to_owned(),
                },
            );
        }
        current
    }

    pub async fn authorize(
        &self,
        action: &Action,
        call_entry: EntryOrdinal,
        now: TimestampMs,
    ) -> Decision {
        let mode = self.observe_mode("approval_gate", now);
        let prepared = self.prepare(action);
        if let Some(reason_key) = child_policy::denial(self.policy, action, prepared.gate_outcome) {
            return self
                .deny(
                    call_entry,
                    action,
                    AuditVerdict::PolicyDenied,
                    t!(reason_key).to_string(),
                    now,
                )
                .await;
        }
        if let PolicyDecision::Allow(basis) = policy::evaluate(prepared.gate_outcome, None, None) {
            return self.allow(call_entry, action, basis, None, now).await;
        }
        let harness_state_write = self.is_harness_state_write(action);
        let coverage = match self.policy {
            ToolPolicy::Headless { .. } => Coverage::ConsultGrants,
            _ => mode_transform::coverage(mode, action, harness_state_write),
        };
        if coverage == Coverage::RunUnreviewed {
            return self
                .allow(
                    call_entry,
                    action,
                    AllowBasis::ModeAllow {
                        mode,
                        reviewer: None,
                    },
                    None,
                    now,
                )
                .await;
        }
        let grants = if coverage == Coverage::ConsultGrants {
            match self.load_grants().await {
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
            }
        } else {
            Vec::new()
        };
        if coverage == Coverage::ConsultGrants {
            let matching = match &prepared.grant_paths {
                GrantPaths::Unresolved => None,
                GrantPaths::Resolved(paths) => grants.iter().find(|grant| {
                    grant_matching::matches_for(
                        self.shell,
                        &grant.key,
                        action,
                        prepared.tokens.as_ref(),
                        paths,
                        &prepared.working_directory,
                    )
                }),
                GrantPaths::NotApplicable => grants.iter().find(|grant| {
                    grant_matching::matches_for(
                        self.shell,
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
        }
        let request = ReviewRequest {
            action,
            working_directory: &prepared.working_directory,
            grants: &grants,
            recent_paths: &[],
            recent_hosts: &[],
        };
        let Some(verdict) = self.review_with_retries(&request, now).await else {
            return self
                .deny(
                    call_entry,
                    action,
                    AuditVerdict::Unavailable,
                    t!(REVIEWER_BROKEN).to_string(),
                    now,
                )
                .await;
        };
        let effect = match self.policy {
            ToolPolicy::Headless { allow_mutations } => headless_verdict_effect(
                action,
                &prepared,
                harness_state_write,
                verdict.kind(),
                allow_mutations,
                &self.workspace_root,
            ),
            _ => mode_transform::verdict_effect(mode, action, harness_state_write, verdict.kind()),
        };
        match effect {
            VerdictEffect::Run => {
                let basis = match verdict.kind() {
                    VerdictKind::Allow => AllowBasis::ReviewerAllow,
                    VerdictKind::Ask => AllowBasis::ModeAllow {
                        mode,
                        reviewer: Some(VerdictKind::Ask),
                    },
                };
                self.allow(call_entry, action, basis, Some(verdict.reason()), now)
                    .await
            }
            VerdictEffect::DowngradeToAsk => {
                self.ask_user(
                    action,
                    &prepared,
                    &Verdict::ask(verdict.reason()),
                    call_entry,
                    now,
                )
                .await
            }
            VerdictEffect::AskUser => {
                self.ask_user(action, &prepared, &verdict, call_entry, now)
                    .await
            }
        }
    }

    /// A failed review is retried with exponential backoff; an exhausted
    /// schedule fails closed with a notice naming the broken reviewer model,
    /// never a silent rejection the user cannot see.
    async fn review_with_retries(
        &self,
        request: &ReviewRequest<'_>,
        now: TimestampMs,
    ) -> Option<Verdict> {
        let model = ReviewerModelKey::resolve(&self.configuration.get())
            .map(|reference| reference.as_str().to_owned())
            .unwrap_or_else(|| "unavailable".to_owned());
        let mut retry = 0;
        loop {
            let started = std::time::Instant::now();
            match self.reviewer.review(request).await {
                Ok(verdict) => {
                    self.debug_log.record(
                        now,
                        DebugEventKind::ProviderRequested {
                            purpose: "reviewer".to_owned(),
                            model,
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
                    return Some(verdict);
                }
                Err(error) if retry < review_retry::MAX_RETRIES => {
                    self.debug_log.record(
                        now,
                        DebugEventKind::Error {
                            operation: "approval_reviewer_retry".to_owned(),
                            context: Some(format!("{model} retry={retry}")),
                            message: error.to_string(),
                        },
                    );
                    tokio::time::sleep(review_retry::retry_delay(retry)).await;
                    retry += 1;
                }
                Err(error) => {
                    let duration_ms = started.elapsed().as_millis() as u64;
                    self.debug_log.record(
                        now,
                        DebugEventKind::ProviderRequested {
                            purpose: "reviewer".to_owned(),
                            model: model.clone(),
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
                    self.debug_log.record(
                        now,
                        DebugEventKind::Error {
                            operation: "approval_reviewer".to_owned(),
                            context: Some(model),
                            message: error.to_string(),
                        },
                    );
                    return None;
                }
            }
        }
    }

    fn prepare(&self, action: &Action) -> PreparedAction {
        match action {
            Action::Command(command) => {
                let working_directory =
                    path_resolution::canonicalize_or_keep(&command.working_directory);
                let tokens = command_tokens::parse_for(self.shell, &command.command).ok();
                let gate_outcome = self.static_gate_outcome(tokens.as_ref(), &working_directory);
                let grant_paths = match tokens.as_ref() {
                    Some(tokens) => {
                        let raw_paths = if static_gate::has_rule_for(self.shell, tokens) {
                            static_gate::path_arguments_for(self.shell, tokens)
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
        let Some(raw_paths) = static_gate::path_arguments_for(self.shell, tokens) else {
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
        if action.location() != ExecutionLocation::Sandbox {
            return false;
        }
        match action {
            Action::PathWrite(write) => {
                let agents = crate::project_state::project_agents_directory(&self.workspace_root);
                is_within(&agents, &write.path)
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
        } else if matches!(action, Action::WorkflowFanout(_)) {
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
        let mode = self.mode();
        let record = NewApprovalDecision {
            call_entry,
            action_kind: action.kind().to_owned(),
            resource: action.resource(),
            verdict: basis.audit_verdict().as_str().to_owned(),
            reason: reason.map(str::to_owned),
            outcome: AuditOutcome::Allowed.as_str().to_owned(),
            grant_scope: basis.grant_scope().map(|scope| scope.as_str().to_owned()),
        };
        let decision = match self.decisions.record(&record, now).await {
            Ok(_) => Decision::Allowed { basis },
            Err(_) if mode == ApprovalMode::Yolo && !matches!(self.policy, ToolPolicy::Headless { .. }) => {
                self.notices
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(t!(YOLO_AUDIT_LOST).to_string());
                Decision::Allowed { basis }
            }
            Err(_) => Decision::Denied {
                reason: t!(AUDIT_UNAVAILABLE).to_string(),
            },
        };
        self.log_decision(call_entry, action, mode, &record, &decision, now);
        decision
    }

    async fn deny(
        &self,
        call_entry: EntryOrdinal,
        action: &Action,
        verdict: AuditVerdict,
        reason: String,
        now: TimestampMs,
    ) -> Decision {
        let mode = self.mode();
        let record = NewApprovalDecision {
            call_entry,
            action_kind: action.kind().to_owned(),
            resource: action.resource(),
            verdict: verdict.as_str().to_owned(),
            reason: Some(audit_reason(&reason)),
            outcome: AuditOutcome::Denied.as_str().to_owned(),
            grant_scope: None,
        };
        let decision = match self.decisions.record(&record, now).await {
            Ok(_) => Decision::Denied { reason },
            Err(_) => Decision::Denied {
                reason: t!(AUDIT_UNAVAILABLE).to_string(),
            },
        };
        self.log_decision(call_entry, action, mode, &record, &decision, now);
        decision
    }

    fn log_decision(
        &self,
        call_entry: EntryOrdinal,
        action: &Action,
        mode: ApprovalMode,
        record: &NewApprovalDecision,
        decision: &Decision,
        now: TimestampMs,
    ) {
        let outcome = match decision {
            Decision::Allowed { .. } => "allowed",
            Decision::Denied { .. } => "denied",
        };
        let location = match action.location() {
            ExecutionLocation::Host => "host",
            ExecutionLocation::Sandbox => "sandbox",
        };
        self.debug_log.record(
            now,
            DebugEventKind::ApprovalDecided {
                call_entry: call_entry.0,
                action_kind: record.action_kind.clone(),
                resource: record.resource.clone(),
                location: location.to_owned(),
                mode: mode.as_str().to_owned(),
                verdict: record.verdict.clone(),
                outcome: outcome.to_owned(),
                grant_scope: record.grant_scope.clone(),
                reason: record.reason.clone(),
            },
        );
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

fn headless_verdict_effect(
    action: &Action,
    prepared: &PreparedAction,
    harness_state_write: bool,
    verdict: VerdictKind,
    allow_mutations: bool,
    workspace_root: &Path,
) -> VerdictEffect {
    if verdict == VerdictKind::Ask || is_credential_boundary(action, prepared) {
        return VerdictEffect::AskUser;
    }
    if !allow_mutations {
        return mode_transform::verdict_effect(
            ApprovalMode::Manual,
            action,
            harness_state_write,
            VerdictKind::Allow,
        );
    }
    if matches!(action, Action::MemoryWrite(_)) || harness_state_write {
        return VerdictEffect::DowngradeToAsk;
    }
    match action {
        Action::PathWrite(write) => {
            let path = path_resolution::canonicalize_or_keep(&write.path);
            if is_within(workspace_root, &path) {
                VerdictEffect::Run
            } else {
                VerdictEffect::DowngradeToAsk
            }
        }
        Action::Command(_) => {
            let in_workspace = is_within(workspace_root, &prepared.working_directory)
                && match &prepared.grant_paths {
                    GrantPaths::Resolved(paths) => {
                        paths.iter().all(|path| is_within(workspace_root, path))
                    }
                    GrantPaths::NotApplicable => true,
                    GrantPaths::Unresolved => false,
                };
            if in_workspace {
                VerdictEffect::Run
            } else {
                VerdictEffect::DowngradeToAsk
            }
        }
        _ => mode_transform::verdict_effect(
            ApprovalMode::Manual,
            action,
            harness_state_write,
            VerdictKind::Allow,
        ),
    }
}

fn is_credential_boundary(action: &Action, prepared: &PreparedAction) -> bool {
    let touches_auth_db = |path: &Path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name == "auth.db")
    };
    match action {
        Action::PathRead(read) => {
            let path = path_resolution::canonicalize_or_keep(&read.path);
            touches_auth_db(&path)
        }
        Action::PathWrite(write) => {
            let path = path_resolution::canonicalize_or_keep(&write.path);
            touches_auth_db(&path)
        }
        Action::Command(command) => {
            let resolved_auth = match &prepared.grant_paths {
                GrantPaths::Resolved(paths) => paths.iter().any(|path| touches_auth_db(path)),
                GrantPaths::NotApplicable | GrantPaths::Unresolved => false,
            };
            resolved_auth
                || command.command.contains("auth.db")
                || command.command.contains(".lh/auth")
        }
        _ => false,
    }
}

fn audit_reason(reason: &str) -> String {
    reason.chars().take(200).collect()
}
