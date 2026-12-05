use rust_i18n::t;

use crate::{
    entry_tree::EntryOrdinal,
    session_debug_log::DebugEventKind,
    store::TimestampMs,
};

use super::{
    action::{Action, ExecutionLocation},
    child_policy::ToolPolicy,
    decisions::NewApprovalDecision,
    gate::ApprovalGate,
    mode::ApprovalMode,
    strings::{AUDIT_UNAVAILABLE, YOLO_AUDIT_LOST},
    verdict::{AllowBasis, AuditOutcome, AuditVerdict, Decision, Verdict, VerdictKind},
};

impl ApprovalGate {
    pub(super) async fn allow(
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
            Err(_)
                if mode == ApprovalMode::Yolo
                    && !matches!(self.policy, ToolPolicy::Headless { .. }) =>
            {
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

    pub(super) async fn deny(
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

pub(super) fn audit_verdict(verdict: &Verdict) -> AuditVerdict {
    match verdict.kind() {
        VerdictKind::Allow => AuditVerdict::ReviewerAllow,
        VerdictKind::Ask => AuditVerdict::ReviewerAsk,
    }
}

fn audit_reason(reason: &str) -> String {
    reason.chars().take(200).collect()
}
