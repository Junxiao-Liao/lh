use super::{
    agent_store::DynamicWorkflowAgentRecord,
    run_store::{DynamicWorkflowRunRecord, DynamicWorkflowStore},
};
use crate::{
    dynamic_workflows::{error::DynamicWorkflowsError, script::DynamicWorkflowOrigin},
    session_events::{
        DynamicWorkflowAgentState, DynamicWorkflowAgentSummary, DynamicWorkflowRunId,
        DynamicWorkflowRunState,
    },
    store::TimestampMs,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DynamicWorkflowRunOverview {
    pub run_id: DynamicWorkflowRunId,
    pub name: String,
    pub origin: DynamicWorkflowOrigin,
    pub state: DynamicWorkflowRunState,
    pub budget_tokens: Option<u64>,
    pub spent_tokens: u64,
    pub agents: usize,
    pub ended_agents: usize,
    pub started_at: TimestampMs,
    pub ended_at: Option<TimestampMs>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DynamicWorkflowRunDetails {
    pub overview: DynamicWorkflowRunOverview,
    pub script: String,
    pub script_changed_at: Option<TimestampMs>,
    pub arguments: String,
    pub result: Option<String>,
    pub phases: Vec<DynamicWorkflowPhase>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DynamicWorkflowPhase {
    pub name: Option<String>,
    pub agents: Vec<DynamicWorkflowAgent>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DynamicWorkflowAgent {
    pub summary: DynamicWorkflowAgentSummary,
    pub report: Option<String>,
    pub queued_at: TimestampMs,
    pub started_at: Option<TimestampMs>,
    pub ended_at: Option<TimestampMs>,
}

impl DynamicWorkflowStore {
    pub(crate) async fn run_overviews(
        &self,
    ) -> Result<Vec<DynamicWorkflowRunOverview>, DynamicWorkflowsError> {
        let mut overviews = Vec::new();
        for run in self.runs().await? {
            let agents = self.agents(&run.run_id).await?;
            overviews.push(overview(&run, &agents));
        }
        Ok(overviews)
    }

    pub(crate) async fn kept_reports(
        &self,
        run_id: &DynamicWorkflowRunId,
    ) -> Result<usize, DynamicWorkflowsError> {
        let agents = self.agents(run_id).await?;
        Ok(last_attempts(&agents)
            .iter()
            .filter(|agent| agent.state == DynamicWorkflowAgentState::Completed)
            .count())
    }

    pub(crate) async fn run_details(
        &self,
        run_id: &DynamicWorkflowRunId,
    ) -> Result<Option<DynamicWorkflowRunDetails>, DynamicWorkflowsError> {
        let Some(run) = self.run(run_id).await? else {
            return Ok(None);
        };
        let agents = self.agents(run_id).await?;
        Ok(Some(DynamicWorkflowRunDetails {
            overview: overview(&run, &agents),
            phases: phases(last_attempts(&agents)),
            script: run.script,
            script_changed_at: run.script_changed_at,
            arguments: run.arguments,
            result: run.result,
        }))
    }
}

fn overview(
    run: &DynamicWorkflowRunRecord,
    agents: &[DynamicWorkflowAgentRecord],
) -> DynamicWorkflowRunOverview {
    let shown = last_attempts(agents);
    DynamicWorkflowRunOverview {
        run_id: run.run_id.clone(),
        name: run.name.clone(),
        origin: run.origin,
        state: run.state,
        budget_tokens: run.budget_tokens,
        spent_tokens: agents.iter().filter_map(|agent| agent.tokens).sum(),
        agents: shown.len(),
        ended_agents: shown
            .iter()
            .filter(|agent| !agent.state.is_active())
            .count(),
        started_at: run.created_at,
        ended_at: run.ended_at,
    }
}

fn last_attempts(agents: &[DynamicWorkflowAgentRecord]) -> Vec<&DynamicWorkflowAgentRecord> {
    agents
        .iter()
        .enumerate()
        .filter(|(index, agent)| {
            agent.call_position.is_none()
                || agents
                    .iter()
                    .skip(index + 1)
                    .all(|later| later.call_position != agent.call_position)
        })
        .map(|(_, agent)| agent)
        .collect()
}

fn phases(agents: Vec<&DynamicWorkflowAgentRecord>) -> Vec<DynamicWorkflowPhase> {
    let mut phases: Vec<DynamicWorkflowPhase> = Vec::new();
    for record in agents {
        let agent = DynamicWorkflowAgent {
            summary: record.summary(),
            report: record.report.clone(),
            queued_at: record.created_at,
            started_at: record.started_at,
            ended_at: record.ended_at,
        };
        match phases.iter_mut().find(|phase| phase.name == record.phase) {
            Some(phase) => phase.agents.push(agent),
            None => phases.push(DynamicWorkflowPhase {
                name: record.phase.clone(),
                agents: vec![agent],
            }),
        }
    }
    phases
}
