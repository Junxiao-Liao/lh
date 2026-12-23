use rust_i18n::t;

use super::{
    orm::{ActionKindRow, ApprovalDecisionRow, GrantScopeRow, OutcomeRow, VerdictRow},
    types::{ApprovalDecision, NewApprovalDecision},
};
use crate::{
    entry_tree::EntryTree,
    store::{SessionDatabase, TimestampMs, failure},
    tools::approval::{error::ApprovalError, strings::OPERATION_RECORD_APPROVAL_DECISION},
};

#[derive(Clone)]
pub(crate) struct ApprovalDecisions {
    database: SessionDatabase,
    entry_tree: EntryTree,
}

impl ApprovalDecisions {
    pub(crate) fn new(database: &SessionDatabase) -> Self {
        Self {
            database: database.clone(),
            entry_tree: EntryTree::new(database),
        }
    }

    pub(crate) async fn record(
        &self,
        decision: &NewApprovalDecision,
        now: TimestampMs,
    ) -> Result<ApprovalDecision, ApprovalError> {
        if !self
            .entry_tree
            .exists(decision.call_entry)
            .await
            .map_err(ApprovalError::EntryTree)?
        {
            return Err(ApprovalError::UnknownEntry {
                ordinal: decision.call_entry,
            });
        }
        let mut db = self.database.db();
        insert(&mut db, decision, now)
            .await
            .map_err(failure::<ApprovalError>(
                self.database.path(),
                t!(OPERATION_RECORD_APPROVAL_DECISION).to_string(),
            ))
    }
}

async fn insert(
    db: &mut toasty::Db,
    decision: &NewApprovalDecision,
    now: TimestampMs,
) -> toasty::Result<ApprovalDecision> {
    let row = toasty::create!(ApprovalDecisionRow {
        call_entry: decision.call_entry,
        action_kind: ActionKindRow::parse_runtime(&decision.action_kind).ok_or_else(|| unknown(
            t!(super::super::strings::FIELD_ACTION_KIND).as_ref(),
            &decision.action_kind
        ))?,
        resource: decision.resource.as_str(),
        verdict: VerdictRow::parse(&decision.verdict).ok_or_else(|| unknown(
            t!(super::super::strings::FIELD_VERDICT).as_ref(),
            &decision.verdict
        ))?,
        reason: decision.reason.clone(),
        outcome: OutcomeRow::parse(&decision.outcome).ok_or_else(|| unknown(
            t!(super::super::strings::FIELD_OUTCOME).as_ref(),
            &decision.outcome
        ))?,
        grant_scope: decision
            .grant_scope
            .as_deref()
            .map(|scope| {
                GrantScopeRow::parse(scope).ok_or_else(|| {
                    unknown(t!(super::super::strings::FIELD_GRANT_SCOPE).as_ref(), scope)
                })
            })
            .transpose()?,
        created_at_ms: now,
    })
    .exec(db)
    .await?;
    Ok(row.into())
}

fn unknown(field: &str, value: &str) -> toasty::Error {
    let message = t!(
        super::super::strings::UNKNOWN_STORED_VALUE,
        field = field,
        value = format!("{value:?}")
    )
    .to_string();
    toasty::Error::from_args(format_args!("{message}"))
}

impl From<ApprovalDecisionRow> for ApprovalDecision {
    fn from(row: ApprovalDecisionRow) -> Self {
        Self {
            seq: row.decision_seq,
            call_entry: row.call_entry,
            action_kind: row.action_kind.as_runtime_str().to_owned(),
            resource: row.resource,
            verdict: row.verdict.as_str().to_owned(),
            reason: row.reason,
            outcome: row.outcome.as_str().to_owned(),
            grant_scope: row.grant_scope.map(|scope| scope.as_str().to_owned()),
            created_at: row.created_at_ms,
        }
    }
}
