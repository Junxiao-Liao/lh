use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use rust_i18n::t;
use tokio::sync::RwLock;
use tokio_util::sync::CancellationToken;

use crate::{
    configuration::{Configuration, SharedConfiguration},
    entry_tree::EntryOrdinal,
    provider::RetryPatience,
    session_debug_log::{DebugEventKind, SessionDebugLog},
    session_events::{EventSink, NullEventSink, SessionEvent},
    store::{SessionDatabase, TimestampMs},
};

use super::{
    action::Action,
    answerer::{Answerer, UnavailableAnswerer},
    approver::Approver,
    child_policy::{self, ToolPolicy},
    decisions::ApprovalDecisions,
    grant_key::{GrantKey, GrantRecord},
    grant_matching,
    grants::{ProjectGrantStore, SessionGrants},
    mode::{ApprovalMode, ApprovalModeKey},
    mode_transform::{self, Coverage, VerdictEffect},
    path_resolution,
    policy::{self, PolicyDecision},
    prepare::{self, GrantPaths, PreparedAction},
    prompt_flow::PromptRequest,
    review_loop,
    reviewer::{FailClosedReviewer, ReviewRequest, Reviewer},
    shell_kind::ShellKind,
    strings::{GRANT_STORE_UNAVAILABLE, REVIEWER_BROKEN},
    verdict::{AllowBasis, AuditVerdict, Decision, StoredGrantScope, Verdict, VerdictKind},
};

struct CachedSessionGrants {
    generation: u64,
    records: Vec<GrantRecord>,
}

pub(crate) struct ApprovalGate {
    pub(super) workspace_root: PathBuf,
    pub(super) project_grants: ProjectGrantStore,
    pub(super) session_grants: SessionGrants,
    cached_session_grants: RwLock<Option<CachedSessionGrants>>,
    pub(super) decisions: ApprovalDecisions,
    reviewer: Arc<dyn Reviewer>,
    pub(super) answerer: Arc<dyn Answerer>,
    configuration: SharedConfiguration,
    events: Arc<dyn EventSink>,
    pub(super) policy: ToolPolicy,
    pub(super) notices: Mutex<Vec<String>>,
    pub(super) debug_log: Arc<SessionDebugLog>,
    mode_override: Mutex<Option<ApprovalMode>>,
    last_mode: Mutex<ApprovalMode>,
    shell: ShellKind,
    pub(super) user_waits: Mutex<BTreeMap<EntryOrdinal, Duration>>,
}

impl ApprovalGate {
    pub(crate) fn new(
        workspace_root: &Path,
        database: &SessionDatabase,
        project_grants: ProjectGrantStore,
    ) -> Self {
        let workspace_root = path_resolution::canonicalize_or_keep(workspace_root);
        Self {
            project_grants,
            session_grants: SessionGrants::new(database),
            cached_session_grants: RwLock::new(None),
            decisions: ApprovalDecisions::new(database),
            workspace_root,
            reviewer: Arc::new(FailClosedReviewer),
            answerer: Arc::new(UnavailableAnswerer),
            configuration: SharedConfiguration::new(Configuration::default()),
            events: Arc::new(NullEventSink),
            policy: ToolPolicy::Normal,
            notices: Mutex::new(Vec::new()),
            debug_log: SessionDebugLog::noop(),
            mode_override: Mutex::new(None),
            last_mode: Mutex::new(ApprovalMode::Manual),
            shell: ShellKind::current(),
            user_waits: Mutex::new(BTreeMap::new()),
        }
    }

    pub(crate) fn with_reviewer(mut self, reviewer: Arc<dyn Reviewer>) -> Self {
        self.reviewer = reviewer;
        self
    }

    pub(crate) fn with_answerer(mut self, answerer: Arc<dyn Answerer>) -> Self {
        self.answerer = answerer;
        self
    }

    pub(crate) fn with_configuration(mut self, configuration: SharedConfiguration) -> Self {
        self.configuration = configuration;
        let current = self.mode();
        *self
            .last_mode
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = current;
        self
    }

    pub(crate) fn with_debug_log(mut self, debug_log: Arc<SessionDebugLog>) -> Self {
        self.debug_log = debug_log;
        self
    }

    pub(crate) fn with_events(mut self, events: Arc<dyn EventSink>) -> Self {
        self.events = events;
        self
    }

    pub(crate) fn with_policy(mut self, policy: ToolPolicy) -> Self {
        self.policy = policy;
        self
    }

    pub(crate) fn approver(&self) -> Approver<'_> {
        Approver::new(self)
    }

    pub(crate) fn drain_notices(&self) -> Vec<String> {
        std::mem::take(
            &mut *self
                .notices
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        )
    }

    pub(super) async fn invalidate_session_grants_cache(&self) {
        *self.cached_session_grants.write().await = None;
    }

    pub(crate) fn mode(&self) -> ApprovalMode {
        let override_mode = *self
            .mode_override
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        override_mode
            .unwrap_or_else(|| ApprovalModeKey::resolve(&self.configuration.get()))
            .resolved_for_variant(cfg!(feature = "sandbox"))
    }

    pub(crate) fn set_mode_override(
        &self,
        mode: ApprovalMode,
        source: &str,
        now: TimestampMs,
    ) -> ApprovalMode {
        let resolved = mode.resolved_for_variant(cfg!(feature = "sandbox"));
        *self
            .mode_override
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(resolved);
        self.observe_mode(source, now)
    }

    pub(crate) fn observe_mode(&self, source: &str, now: TimestampMs) -> ApprovalMode {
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

    pub(crate) async fn authorize(
        &self,
        action: &Action,
        call_entry: EntryOrdinal,
        now: TimestampMs,
        cancel: &CancellationToken,
    ) -> Decision {
        if cancel.is_cancelled() {
            return self.deny_unavailable(call_entry, action, now).await;
        }
        let mode = self.observe_mode("approval_gate", now);
        let prepared = prepare::prepare(action, &self.workspace_root, self.shell);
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
        let harness_state_write = prepare::is_harness_state_write(action);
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
        let grants = match self.consult_grants(action, &prepared, coverage).await {
            Ok(GrantCheck::Allowed(basis)) => {
                return self.allow(call_entry, action, basis, None, now).await;
            }
            Ok(GrantCheck::Continue(grants)) => grants,
            Err(StoreFailure) => {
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
        let verdict = match self
            .review_action(action, &prepared, &grants, now, cancel)
            .await
        {
            ReviewStatus::Cancelled => return self.deny_unavailable(call_entry, action, now).await,
            ReviewStatus::Broken => {
                return self
                    .deny(
                        call_entry,
                        action,
                        AuditVerdict::Unavailable,
                        t!(REVIEWER_BROKEN).to_string(),
                        now,
                    )
                    .await;
            }
            ReviewStatus::Verdict(verdict) => verdict,
        };
        self.apply_verdict(
            PromptRequest {
                action,
                prepared: &prepared,
                verdict: &verdict,
                grants_apply: coverage == Coverage::ConsultGrants,
                call_entry,
                now,
                cancel,
            },
            mode,
            harness_state_write,
        )
        .await
    }

    async fn deny_unavailable(
        &self,
        call_entry: EntryOrdinal,
        action: &Action,
        now: TimestampMs,
    ) -> Decision {
        self.deny(
            call_entry,
            action,
            AuditVerdict::Unavailable,
            t!(super::strings::ANSWER_UNAVAILABLE).to_string(),
            now,
        )
        .await
    }

    async fn consult_grants(
        &self,
        action: &Action,
        prepared: &PreparedAction,
        coverage: Coverage,
    ) -> Result<GrantCheck, StoreFailure> {
        if coverage != Coverage::ConsultGrants {
            return Ok(GrantCheck::Continue(Vec::new()));
        }
        let grants = self.load_grants().await?;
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
            return Ok(GrantCheck::Allowed(basis));
        }
        Ok(GrantCheck::Continue(grants))
    }

    async fn review_action(
        &self,
        action: &Action,
        prepared: &PreparedAction,
        grants: &[GrantRecord],
        now: TimestampMs,
        cancel: &CancellationToken,
    ) -> ReviewStatus {
        let request = ReviewRequest {
            action,
            working_directory: &prepared.working_directory,
            grants,
            recent_paths: &[],
            recent_hosts: &[],
            patience: match self.policy {
                ToolPolicy::Headless { .. } => RetryPatience::Outage,
                _ => RetryPatience::Brief,
            },
            on_pause: &|pause| self.events.emit(SessionEvent::RequestPaused(pause)),
            cancel,
        };
        tokio::select! {
            biased;
            _ = cancel.cancelled() => ReviewStatus::Cancelled,
            verdict = review_loop::review_with_retries(
                self.reviewer.as_ref(),
                &self.configuration,
                &self.debug_log,
                &request,
                now,
            ) => match verdict {
                Some(verdict) => ReviewStatus::Verdict(verdict),
                None => ReviewStatus::Broken,
            },
        }
    }

    async fn apply_verdict(
        &self,
        request: PromptRequest<'_>,
        mode: ApprovalMode,
        harness_state_write: bool,
    ) -> Decision {
        let effect = match self.policy {
            ToolPolicy::Headless { allow_mutations } => prepare::headless_verdict_effect(
                request.action,
                request.prepared,
                harness_state_write,
                request.verdict.kind(),
                allow_mutations,
                &self.workspace_root,
            ),
            _ => mode_transform::verdict_effect(
                mode,
                request.action,
                harness_state_write,
                request.verdict.kind(),
            ),
        };
        match effect {
            VerdictEffect::Run => {
                let basis = match request.verdict.kind() {
                    VerdictKind::Allow => AllowBasis::ReviewerAllow,
                    VerdictKind::Ask => AllowBasis::ModeAllow {
                        mode,
                        reviewer: Some(VerdictKind::Ask),
                    },
                };
                self.allow(
                    request.call_entry,
                    request.action,
                    basis,
                    Some(request.verdict.reason()),
                    request.now,
                )
                .await
            }
            VerdictEffect::DowngradeToAsk => {
                let downgraded = Verdict::ask(request.verdict.reason());
                self.ask_user(PromptRequest {
                    verdict: &downgraded,
                    ..request
                })
                .await
            }
            VerdictEffect::AskUser => self.ask_user(request).await,
        }
    }

    async fn load_session_grants(&self) -> Result<Vec<GrantRecord>, StoreFailure> {
        let generation = SessionGrants::generation();
        {
            let guard = self.cached_session_grants.read().await;
            if let Some(cached) = guard.as_ref()
                && cached.generation == generation
            {
                return Ok(cached.records.clone());
            }
        }
        let rows = self
            .session_grants
            .grants()
            .await
            .map_err(|_| StoreFailure)?;
        let records: Vec<GrantRecord> = rows
            .iter()
            .filter_map(|row| GrantKey::from_row(row, StoredGrantScope::Session).ok())
            .collect();
        if SessionGrants::generation() == generation {
            let mut guard = self.cached_session_grants.write().await;
            *guard = Some(CachedSessionGrants {
                generation,
                records: records.clone(),
            });
        }
        Ok(records)
    }

    async fn load_grants(&self) -> Result<Vec<GrantRecord>, StoreFailure> {
        let session_records = self.load_session_grants().await?;
        let project_rows = self
            .project_grants
            .grants()
            .await
            .map_err(|_| StoreFailure)?;
        let mut grants = Vec::with_capacity(session_records.len() + project_rows.len());
        grants.extend(session_records);
        for row in project_rows {
            if let Ok(record) = GrantKey::from_row(&row, StoredGrantScope::Project) {
                grants.push(record);
            }
        }
        Ok(grants)
    }
}

struct StoreFailure;

enum GrantCheck {
    Allowed(AllowBasis),
    Continue(Vec<GrantRecord>),
}

enum ReviewStatus {
    Cancelled,
    Broken,
    Verdict(Verdict),
}
