use crate::provider::{ModelRequest, Usage, estimate_request_tokens, estimate_text_tokens};

use super::types::StepRecord;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct BudgetSnapshot {
    pub total_budget: u64,
    pub reserve_tokens: u64,
    pub exploration_limit: u64,
    pub tokens_spent: u64,
    pub tool_calls: u32,
    pub max_tool_calls: u32,
}

impl BudgetSnapshot {
    pub(super) fn from_steps(
        total_budget: u64,
        reserve_percent: u8,
        max_tool_calls: u32,
        steps: &[StepRecord],
    ) -> Self {
        let clamped_reserve = u64::from(reserve_percent.min(50));
        let reserve_tokens = total_budget.saturating_mul(clamped_reserve) / 100;
        let exploration_limit = total_budget.saturating_sub(reserve_tokens);
        let tokens_spent = steps
            .iter()
            .fold(0u64, |acc, step| acc.saturating_add(step.tokens_spent));
        let tool_calls = steps
            .iter()
            .fold(0u32, |acc, step| acc.saturating_add(step.tool_calls));
        Self {
            total_budget,
            reserve_tokens,
            exploration_limit,
            tokens_spent,
            tool_calls,
            max_tool_calls,
        }
    }

    pub(super) fn exploration_remaining(&self) -> u64 {
        self.exploration_limit.saturating_sub(self.tokens_spent)
    }

    pub(super) fn exploration_exhausted(&self) -> bool {
        self.tokens_spent >= self.exploration_limit || self.tool_calls >= self.max_tool_calls
    }

    pub(super) fn soft_warn_reached(&self) -> bool {
        let warn_mark = self.exploration_limit.saturating_mul(85) / 100;
        self.tokens_spent >= warn_mark
    }

    pub(super) fn reserve_available(&self) -> bool {
        self.tokens_spent < self.total_budget
    }
}

pub(super) fn charge_tokens(
    request: &ModelRequest,
    response_text: Option<&str>,
    usage: Option<Usage>,
) -> (u64, bool) {
    match usage {
        Some(usage) => (usage.total_input().saturating_add(usage.output), false),
        None => {
            let input_est = estimate_request_tokens(request);
            let output_est = response_text.map_or(0, estimate_text_tokens);
            (input_est.saturating_add(output_est).max(1), true)
        }
    }
}
