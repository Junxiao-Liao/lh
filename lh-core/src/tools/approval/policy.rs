use rust_i18n::t;

use super::{
    grant_key::GrantRecord,
    strings::REVIEW_UNAVAILABLE,
    verdict::{AllowBasis, Verdict, VerdictKind},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GateOutcome {
    Allowlisted,
    NotAllowlisted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PolicyDecision {
    Allow(AllowBasis),
    AskUser(Verdict),
    Deny(String),
}

pub fn evaluate(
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use crate::store::TimestampMs;
    use crate::tools::approval::grants::GrantId;

    use super::*;
    use crate::tools::approval::{
        grant_key::GrantKey,
        verdict::{GrantScope, StoredGrantScope},
    };

    fn grant() -> GrantRecord {
        GrantRecord {
            id: GrantId(1),
            key: GrantKey::Path {
                path: std::path::PathBuf::from("/work"),
            },
            scope: StoredGrantScope::Session,
            created_at: TimestampMs(1),
        }
    }

    #[test]
    fn the_static_gate_and_a_stored_grant_win_over_the_reviewer() {
        assert_eq!(
            evaluate(
                GateOutcome::Allowlisted,
                Some(&grant()),
                Some(&Verdict::ask("no"))
            ),
            PolicyDecision::Allow(AllowBasis::StaticGate)
        );
        assert_eq!(
            evaluate(
                GateOutcome::NotAllowlisted,
                Some(&grant()),
                Some(&Verdict::ask("no"))
            ),
            PolicyDecision::Allow(AllowBasis::StoredGrant(StoredGrantScope::Session))
        );
    }

    #[test]
    fn every_reviewer_verdict_maps_to_a_policy_decision() {
        assert_eq!(
            evaluate(
                GateOutcome::NotAllowlisted,
                None,
                Some(&Verdict::allow("read-only"))
            ),
            PolicyDecision::Allow(AllowBasis::ReviewerAllow)
        );
        assert_eq!(
            evaluate(
                GateOutcome::NotAllowlisted,
                None,
                Some(&Verdict::ask("needs a decision"))
            ),
            PolicyDecision::AskUser(Verdict::ask("needs a decision"))
        );
    }

    #[test]
    fn a_missing_reviewer_fails_closed_and_an_empty_reason_still_escalates() {
        assert!(matches!(
            evaluate(GateOutcome::NotAllowlisted, None, None),
            PolicyDecision::Deny(_)
        ));
        assert_eq!(
            evaluate(GateOutcome::NotAllowlisted, None, Some(&Verdict::ask(""))),
            PolicyDecision::AskUser(Verdict::ask(""))
        );
        assert_eq!(
            AllowBasis::UserGrant {
                scope: GrantScope::Once,
                verdict: VerdictKind::Ask,
            }
            .grant_scope(),
            Some(GrantScope::Once)
        );
    }
}
