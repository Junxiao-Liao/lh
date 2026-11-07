use super::super::{
    TimestampMs,
    schema::{ActionKindRow, ApprovalDecisionRow, GrantScopeRow, OutcomeRow, VerdictRow},
};
use super::types::{ApprovalDecision, NewApprovalDecision};

pub(crate) async fn insert(
    db: &mut toasty::Db,
    decision: &NewApprovalDecision,
    now: TimestampMs,
) -> toasty::Result<ApprovalDecision> {
    let row = toasty::create!(ApprovalDecisionRow {
        call_entry: decision.call_entry,
        action_kind: ActionKindRow::parse(&decision.action_kind)
            .ok_or_else(|| unknown("action kind", &decision.action_kind))?,
        resource: decision.resource.as_str(),
        verdict: VerdictRow::parse(&decision.verdict)
            .ok_or_else(|| unknown("verdict", &decision.verdict))?,
        reason: decision.reason.clone(),
        outcome: OutcomeRow::parse(&decision.outcome)
            .ok_or_else(|| unknown("outcome", &decision.outcome))?,
        grant_scope: decision
            .grant_scope
            .as_deref()
            .map(|scope| {
                GrantScopeRow::parse(scope).ok_or_else(|| unknown("grant scope", scope))
            })
            .transpose()?,
        created_at_ms: now,
    })
    .exec(db)
    .await?;
    Ok(row.into())
}

pub(crate) async fn list(db: &mut toasty::Db) -> toasty::Result<Vec<ApprovalDecision>> {
    let rows = ApprovalDecisionRow::all()
        .order_by(ApprovalDecisionRow::fields().decision_seq().asc())
        .exec(db)
        .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

fn unknown(field: &str, value: &str) -> toasty::Error {
    toasty::Error::from_args(format_args!("unknown approval {field} {value:?}"))
}

impl From<ApprovalDecisionRow> for ApprovalDecision {
    fn from(row: ApprovalDecisionRow) -> Self {
        Self {
            seq: row.decision_seq,
            call_entry: row.call_entry,
            action_kind: row.action_kind.as_str().to_owned(),
            resource: row.resource,
            verdict: row.verdict.as_str().to_owned(),
            reason: row.reason,
            outcome: row.outcome.as_str().to_owned(),
            grant_scope: row.grant_scope.map(|scope| scope.as_str().to_owned()),
            created_at: row.created_at_ms,
        }
    }
}
