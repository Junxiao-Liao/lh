use std::collections::BTreeMap;

use lh_core::api::dynamic_workflows::{DynamicWorkflowAgentSummary, DynamicWorkflowSummary};

use super::progress::{SEPARATOR, WorkflowProgress, elapsed_ms};
use crate::ui::on_one_line;

pub struct RunningWorkflow {
    pub summary: DynamicWorkflowSummary,
    agents: BTreeMap<i64, DynamicWorkflowAgentSummary>,
}

impl RunningWorkflow {
    pub fn new(summary: DynamicWorkflowSummary) -> Self {
        Self {
            summary,
            agents: BTreeMap::new(),
        }
    }

    pub fn update_agent(&mut self, agent: DynamicWorkflowAgentSummary) {
        self.agents.insert(agent.start_order, agent);
    }

    pub fn agents(&self) -> impl Iterator<Item = &DynamicWorkflowAgentSummary> {
        self.agents.values()
    }

    pub fn name_and_phase(&self) -> String {
        let phase = self
            .summary
            .phase
            .as_deref()
            .filter(|name| !name.is_empty());
        std::iter::once(self.summary.name.as_str())
            .chain(phase)
            .map(on_one_line)
            .collect::<Vec<_>>()
            .join(SEPARATOR)
    }

    pub fn progress(&self) -> WorkflowProgress {
        WorkflowProgress {
            ended_agents: self
                .agents()
                .filter(|agent| !agent.state.is_active())
                .count(),
            agents: self.agents.len(),
            spent_tokens: self.summary.spent_tokens,
            budget_tokens: self.summary.budget_tokens,
            elapsed_ms: elapsed_ms(self.summary.started_at, None),
        }
    }
}
