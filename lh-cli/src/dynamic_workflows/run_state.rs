use lh_core::api::dynamic_workflows::{
    DynamicWorkflowAgent, DynamicWorkflowAgentState, DynamicWorkflowRunState,
};
use ratatui::style::Color;

use super::{progress::elapsed_ms, strings};
use crate::{
    theme::Theme,
    ui::{
        format_duration_ms,
        glyphs::{FAIL, INTERRUPTED, OK, QUEUED, SKIP, spinner},
        tr,
    },
};

pub fn run_state_name(state: DynamicWorkflowRunState) -> String {
    tr(match state {
        DynamicWorkflowRunState::Running => strings::RUN_STATE_RUNNING,
        DynamicWorkflowRunState::Completed => strings::RUN_STATE_COMPLETED,
        DynamicWorkflowRunState::Failed => strings::RUN_STATE_FAILED,
        DynamicWorkflowRunState::Interrupted => strings::RUN_STATE_INTERRUPTED,
    })
}

pub(super) fn run_state_color(state: DynamicWorkflowRunState, theme: &Theme) -> Color {
    match state {
        DynamicWorkflowRunState::Running => theme.accent,
        DynamicWorkflowRunState::Completed => theme.success,
        DynamicWorkflowRunState::Failed => theme.error,
        DynamicWorkflowRunState::Interrupted => theme.warning,
    }
}

pub(super) fn run_state_glyph(state: DynamicWorkflowRunState, tick: u64) -> &'static str {
    match state {
        DynamicWorkflowRunState::Running => spinner(tick),
        DynamicWorkflowRunState::Completed => OK,
        DynamicWorkflowRunState::Failed => FAIL,
        DynamicWorkflowRunState::Interrupted => INTERRUPTED,
    }
}

pub(super) fn agent_state_color(state: DynamicWorkflowAgentState, theme: &Theme) -> Color {
    match state {
        DynamicWorkflowAgentState::Queued => theme.text_muted,
        DynamicWorkflowAgentState::Running => theme.accent,
        DynamicWorkflowAgentState::Completed => theme.success,
        DynamicWorkflowAgentState::Failed => theme.error,
        DynamicWorkflowAgentState::Stopped
        | DynamicWorkflowAgentState::BudgetSpent
        | DynamicWorkflowAgentState::Interrupted => theme.warning,
    }
}

pub(super) fn agent_state_glyph(state: DynamicWorkflowAgentState, tick: u64) -> &'static str {
    match state {
        DynamicWorkflowAgentState::Queued => QUEUED,
        DynamicWorkflowAgentState::Running => spinner(tick),
        DynamicWorkflowAgentState::Completed => OK,
        DynamicWorkflowAgentState::Failed => FAIL,
        DynamicWorkflowAgentState::BudgetSpent => SKIP,
        DynamicWorkflowAgentState::Stopped | DynamicWorkflowAgentState::Interrupted => INTERRUPTED,
    }
}

pub(super) fn agent_state_or_time(agent: &DynamicWorkflowAgent) -> String {
    let name = match agent.summary.state {
        DynamicWorkflowAgentState::Running | DynamicWorkflowAgentState::Completed => {
            return agent.started_at.map_or_else(String::new, |started_at| {
                format_duration_ms(elapsed_ms(started_at, agent.ended_at))
            });
        }
        DynamicWorkflowAgentState::Queued => strings::AGENT_QUEUED,
        DynamicWorkflowAgentState::Failed => strings::AGENT_FAILED,
        DynamicWorkflowAgentState::Stopped | DynamicWorkflowAgentState::Interrupted => {
            strings::AGENT_STOPPED
        }
        DynamicWorkflowAgentState::BudgetSpent => strings::AGENT_BUDGET_SPENT,
    };
    tr(name)
}
