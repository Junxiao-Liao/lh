use lh_core::api::{dynamic_workflows::DynamicWorkflowRunOverview, storage::TimestampMs};

use super::strings;
use crate::ui::{format_duration_ms, format_tokens, tr_replace};

pub(super) const SEPARATOR: &str = " · ";

pub struct WorkflowProgress {
    pub ended_agents: usize,
    pub agents: usize,
    pub spent_tokens: u64,
    pub budget_tokens: Option<u64>,
    pub elapsed_ms: u64,
}

impl WorkflowProgress {
    pub fn text(&self) -> String {
        let (ended, total) = (self.ended_agents.to_string(), self.agents.to_string());
        let agents = tr_replace(
            strings::AGENTS,
            &[("%{ended}", &ended), ("%{total}", &total)],
        );
        let spent = format_tokens(self.spent_tokens);
        let tokens = self.budget_tokens.map_or_else(
            || spent.clone(),
            |budget| format!("{spent}/{}", format_tokens(budget)),
        );
        let tokens = tr_replace(strings::TOKENS, &[("%{tokens}", &tokens)]);
        [agents, tokens, format_duration_ms(self.elapsed_ms)].join(SEPARATOR)
    }
}

impl From<&DynamicWorkflowRunOverview> for WorkflowProgress {
    fn from(run: &DynamicWorkflowRunOverview) -> Self {
        Self {
            ended_agents: run.ended_agents,
            agents: run.agents,
            spent_tokens: run.spent_tokens,
            budget_tokens: run.budget_tokens,
            elapsed_ms: elapsed_ms(run.started_at, run.ended_at),
        }
    }
}

pub(super) fn elapsed_ms(started_at: TimestampMs, ended_at: Option<TimestampMs>) -> u64 {
    let end = ended_at.unwrap_or_else(crate::engine::now_ms);
    end.0.saturating_sub(started_at.0).max(0) as u64
}
