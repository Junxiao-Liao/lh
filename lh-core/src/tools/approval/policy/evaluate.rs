use rust_i18n::t;

use crate::tools::approval::{
    grant_key::GrantRecord,
    strings::REVIEW_UNAVAILABLE,
    verdict::{AllowBasis, Verdict, VerdictKind},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GateOutcome {
    Allowlisted,
    NotAllowlisted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PolicyDecision {
    Allow(AllowBasis),
    AskUser(Verdict),
    Deny(String),
}

pub(crate) fn evaluate(
    gate: GateOutcome,
    grant: Option<&GrantRecord>,
    reviewer: Option<&Verdict>,
) -> PolicyDecision {
    if gate == GateOutcome::Allowlisted {
        return PolicyDecision::Allow(AllowBasis::StaticGate);
    }
    if let Some(grant) = grant {
        return PolicyDecision::Allow(AllowBasis::StoredGrant(grant.scope));
    }
    match reviewer {
        Some(verdict) => match verdict.kind() {
            VerdictKind::Allow => PolicyDecision::Allow(AllowBasis::ReviewerAllow),
            VerdictKind::Ask => PolicyDecision::AskUser(verdict.clone()),
        },
        None => PolicyDecision::Deny(t!(REVIEW_UNAVAILABLE).to_string()),
    }
}
