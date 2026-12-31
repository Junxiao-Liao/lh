use std::collections::HashSet;

use super::{
    orm::{DynamicWorkflowAgentStateRow, DynamicWorkflowChildRow},
    run_store::DynamicWorkflowStore,
};
use crate::{
    dynamic_workflows::{
        error::DynamicWorkflowsError,
        strings::{OPERATION_LIST_CHILDREN, OPERATION_RECORD_CHILD},
    },
    session_events::{
        DynamicWorkflowAgentState, DynamicWorkflowAgentSummary, DynamicWorkflowRunId,
    },
    store::{SessionId, TimestampMs},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DynamicWorkflowAgentRecord {
    pub run_id: DynamicWorkflowRunId,
    pub start_order: i64,
    pub call_position: Option<String>,
    pub prompt_digest: String,
    pub child_session_id: SessionId,
    pub agent: String,
    pub model: Option<String>,
    pub label: String,
    pub phase: Option<String>,
    pub state: DynamicWorkflowAgentState,
    pub report: Option<String>,
    pub tokens: Option<u64>,
    pub created_at: TimestampMs,
    pub started_at: Option<TimestampMs>,
    pub ended_at: Option<TimestampMs>,
}

impl DynamicWorkflowAgentRecord {
    pub(crate) fn summary(&self) -> DynamicWorkflowAgentSummary {
        DynamicWorkflowAgentSummary {
            start_order: self.start_order,
            label: self.label.clone(),
            phase: self.phase.clone(),
            agent: self.agent.clone(),
            model: self.model.clone(),
            child_session_id: self.started_at.map(|_| self.child_session_id.clone()),
            state: self.state,
            tokens: self.tokens,
        }
    }
}

pub(crate) struct AgentEndUpdate<'a> {
    pub state: DynamicWorkflowAgentState,
    pub report: Option<&'a str>,
    pub tokens: Option<u64>,
    pub ended_at: TimestampMs,
}

impl DynamicWorkflowStore {
    pub(crate) async fn record_agent(
        &self,
        record: &DynamicWorkflowAgentRecord,
    ) -> Result<(), DynamicWorkflowsError> {
        let mut db = self.database.db();
        toasty::create!(DynamicWorkflowChildRow {
            run_id: record.run_id.as_str(),
            start_order: record.start_order,
            prompt_digest: record.prompt_digest.as_str(),
            child_session_id: record.child_session_id.as_str(),
            agent: record.agent.as_str(),
            label: record.label.as_str(),
            report: record.report.clone(),
            created_at_ms: record.created_at,
            call_position: record.call_position.clone(),
            phase: record.phase.clone(),
            model: record.model.clone(),
            state: DynamicWorkflowAgentStateRow::from(record.state),
            tokens: record.tokens.map(|value| value as i64),
            started_at_ms: record.started_at,
            ended_at_ms: record.ended_at,
        })
        .exec(&mut db)
        .await
        .map_err(self.failed(OPERATION_RECORD_CHILD))?;
        Ok(())
    }

    pub(crate) async fn start_agent(
        &self,
        run_id: &DynamicWorkflowRunId,
        start_order: i64,
        now: TimestampMs,
    ) -> Result<(), DynamicWorkflowsError> {
        let mut db = self.database.db();
        DynamicWorkflowChildRow::filter_by_run_id_and_start_order(run_id.as_str(), start_order)
            .update()
            .state(DynamicWorkflowAgentStateRow::Running)
            .started_at_ms(Some(now))
            .exec(&mut db)
            .await
            .map_err(self.failed(OPERATION_RECORD_CHILD))
    }

    pub(crate) async fn end_agent(
        &self,
        run_id: &DynamicWorkflowRunId,
        start_order: i64,
        end: AgentEndUpdate<'_>,
    ) -> Result<(), DynamicWorkflowsError> {
        let mut db = self.database.db();
        DynamicWorkflowChildRow::filter_by_run_id_and_start_order(run_id.as_str(), start_order)
            .update()
            .state(DynamicWorkflowAgentStateRow::from(end.state))
            .report(end.report.map(str::to_owned))
            .tokens(end.tokens.map(|value| value as i64))
            .ended_at_ms(Some(end.ended_at))
            .exec(&mut db)
            .await
            .map_err(self.failed(OPERATION_RECORD_CHILD))
    }

    pub(crate) async fn set_agent_tokens(
        &self,
        run_id: &DynamicWorkflowRunId,
        start_order: i64,
        tokens: u64,
    ) -> Result<(), DynamicWorkflowsError> {
        let mut db = self.database.db();
        DynamicWorkflowChildRow::filter_by_run_id_and_start_order(run_id.as_str(), start_order)
            .update()
            .tokens(Some(tokens as i64))
            .exec(&mut db)
            .await
            .map_err(self.failed(OPERATION_RECORD_CHILD))
    }

    pub(crate) async fn agents(
        &self,
        run_id: &DynamicWorkflowRunId,
    ) -> Result<Vec<DynamicWorkflowAgentRecord>, DynamicWorkflowsError> {
        let mut db = self.database.db();
        let mut records = DynamicWorkflowChildRow::filter_by_run_id(run_id.as_str())
            .exec(&mut db)
            .await
            .map_err(self.failed(OPERATION_LIST_CHILDREN))?
            .into_iter()
            .map(TryInto::try_into)
            .collect::<Result<Vec<DynamicWorkflowAgentRecord>, _>>()?;
        records.sort_by_key(|record| record.start_order);
        Ok(records)
    }

    pub(crate) async fn agent_session_ids(&self) -> Result<HashSet<String>, DynamicWorkflowsError> {
        let mut db = self.database.db();
        let rows = DynamicWorkflowChildRow::all()
            .exec(&mut db)
            .await
            .map_err(self.failed(OPERATION_LIST_CHILDREN))?;
        Ok(rows.into_iter().map(|row| row.child_session_id).collect())
    }

    pub(crate) async fn end_unfinished_agents(
        &self,
        run_id: &DynamicWorkflowRunId,
        now: TimestampMs,
    ) -> Result<Vec<DynamicWorkflowAgentRecord>, DynamicWorkflowsError> {
        let mut unfinished = self.agents(run_id).await?;
        unfinished.retain(|record| record.state.is_active());
        for record in &mut unfinished {
            record.state = DynamicWorkflowAgentState::Interrupted;
            record.ended_at = Some(now);
            self.end_agent(
                run_id,
                record.start_order,
                AgentEndUpdate {
                    state: record.state,
                    report: None,
                    tokens: record.tokens,
                    ended_at: now,
                },
            )
            .await?;
        }
        Ok(unfinished)
    }
}

impl TryFrom<DynamicWorkflowChildRow> for DynamicWorkflowAgentRecord {
    type Error = DynamicWorkflowsError;

    fn try_from(row: DynamicWorkflowChildRow) -> Result<Self, Self::Error> {
        Ok(Self {
            run_id: DynamicWorkflowRunId::new(row.run_id)?,
            start_order: row.start_order,
            call_position: row.call_position,
            prompt_digest: row.prompt_digest,
            child_session_id: SessionId::new(row.child_session_id)?,
            agent: row.agent,
            model: row.model,
            label: row.label,
            phase: row.phase,
            state: row.state.into(),
            report: row.report,
            tokens: row.tokens.map(|value| value as u64),
            created_at: row.created_at_ms,
            started_at: row.started_at_ms,
            ended_at: row.ended_at_ms,
        })
    }
}
