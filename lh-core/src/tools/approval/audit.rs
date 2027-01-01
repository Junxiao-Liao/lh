use rust_i18n::t;

use crate::{entry_tree::EntryOrdinal, store::TimestampMs};

use super::{
    action::Action,
    child_policy::ToolPolicy,
    decisions::NewApprovalDecision,
    gate::ApprovalGate,
    mode::ApprovalMode,
    strings::{AUDIT_UNAVAILABLE, YOLO_AUDIT_LOST},
    verdict::{AllowBasis, AuditOutcome, AuditVerdict, Decision},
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
            reason: reason
                .filter(|reason| !reason.is_empty())
                .map(str::to_owned),
            outcome: AuditOutcome::Allowed.as_str().to_owned(),
            grant_scope: basis.grant_scope().map(|scope| scope.as_str().to_owned()),
        };
        match self.decisions.record(&record, now).await {
            Ok(_) => Decision::Allowed { basis },
            Err(_)
                if mode == ApprovalMode::Yolo
                    && !matches!(self.policy, ToolPolicy::Headless { .. }) =>
            {
                self.notices
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(t!(YOLO_AUDIT_LOST).to_string());
                Decision::Allowed { basis }
            }
            Err(_) => Decision::Denied {
                reason: t!(AUDIT_UNAVAILABLE).to_string(),
            },
        }
    }

    pub(super) async fn deny(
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

fn audit_reason(reason: &str) -> String {
    reason.chars().take(200).collect()
}
