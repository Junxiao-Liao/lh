use rusqlite::{Connection, Row, params};

use super::super::TimestampMs;
use super::types::{ApprovalDecision, NewApprovalDecision};

pub(crate) fn insert(
    connection: &Connection,
    decision: &NewApprovalDecision,
    now: TimestampMs,
) -> rusqlite::Result<ApprovalDecision> {
    connection.execute(
        "INSERT INTO approval_decision
             (call_entry, action_kind, resource, verdict, reason, outcome, grant_scope, created_at_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            decision.call_entry,
            decision.action_kind,
            decision.resource,
            decision.verdict,
            decision.reason,
            decision.outcome,
            decision.grant_scope,
            now
        ],
    )?;
    Ok(ApprovalDecision {
        seq: connection.last_insert_rowid(),
        call_entry: decision.call_entry,
        action_kind: decision.action_kind.clone(),
        resource: decision.resource.clone(),
        verdict: decision.verdict.clone(),
        reason: decision.reason.clone(),
        outcome: decision.outcome.clone(),
        grant_scope: decision.grant_scope.clone(),
        created_at: now,
    })
}

pub(crate) fn list(connection: &Connection) -> rusqlite::Result<Vec<ApprovalDecision>> {
    let mut statement = connection.prepare(
        "SELECT decision_seq, call_entry, action_kind, resource, verdict, reason,
                outcome, grant_scope, created_at_ms
         FROM approval_decision ORDER BY decision_seq",
    )?;
    statement.query_map([], decision_row)?.collect()
}

fn decision_row(row: &Row<'_>) -> rusqlite::Result<ApprovalDecision> {
    Ok(ApprovalDecision {
        seq: row.get(0)?,
        call_entry: row.get(1)?,
        action_kind: row.get(2)?,
        resource: row.get(3)?,
        verdict: row.get(4)?,
        reason: row.get(5)?,
        outcome: row.get(6)?,
        grant_scope: row.get(7)?,
        created_at: row.get(8)?,
    })
}
