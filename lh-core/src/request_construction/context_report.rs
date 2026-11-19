//! The read-only context view: the next request's sections and free space,
//! computed locally. A reported baseline wins over the estimate; the trailing
//! change is labeled estimated, and an unknown window or missing telemetry is
//! unavailable rather than zero.

use crate::provider::{
    Usage, estimate_message_tokens, estimate_request_tokens, estimate_text_tokens,
    estimate_tool_tokens,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextSectionKind {
    Guidance,
    MemoryIndex,
    Plan,
    ToolSchemas,
    Conversation,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContextSection {
    pub kind: ContextSectionKind,
    pub present: bool,
    pub estimated_tokens: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UsageBaseline {
    pub reported: Usage,
    pub trailing_estimate: u64,
}

impl UsageBaseline {
    pub fn total(&self) -> u64 {
        self.reported.total_input() + self.reported.output + self.trailing_estimate
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContextReport {
    pub sections: Vec<ContextSection>,
    pub baseline: Option<UsageBaseline>,
    pub total_estimated: u64,
    pub window: Option<u64>,
    pub free_space: Option<u64>,
}

pub fn assemble_context_report(
    request: &crate::provider::ModelRequest,
    memory_present: bool,
    plan_present: bool,
    baseline: Option<UsageBaseline>,
    window: Option<u64>,
) -> ContextReport {
    // The prefix sections ride `system` in a fixed order: memory, then plan.
    let mut system = request.system.iter();
    let memory_tokens: u64 = if memory_present {
        system
            .next()
            .map(|section| estimate_text_tokens(section))
            .unwrap_or(0)
    } else {
        0
    };
    let plan_tokens: u64 = if plan_present {
        system
            .next()
            .map(|section| estimate_text_tokens(section))
            .unwrap_or(0)
    } else {
        0
    };
    let tool_tokens: u64 = request.tools.iter().map(estimate_tool_tokens).sum();
    let conversation_tokens: u64 = request
        .messages
        .iter()
        .map(estimate_message_tokens)
        .sum();
    let sections = vec![
        ContextSection {
            kind: ContextSectionKind::Guidance,
            present: false,
            estimated_tokens: 0,
        },
        ContextSection {
            kind: ContextSectionKind::MemoryIndex,
            present: memory_present,
            estimated_tokens: memory_tokens,
        },
        ContextSection {
            kind: ContextSectionKind::Plan,
            present: plan_present,
            estimated_tokens: plan_tokens,
        },
        ContextSection {
            kind: ContextSectionKind::ToolSchemas,
            present: !request.tools.is_empty(),
            estimated_tokens: tool_tokens,
        },
        ContextSection {
            kind: ContextSectionKind::Conversation,
            present: !request.messages.is_empty(),
            estimated_tokens: conversation_tokens,
        },
    ];
    let total_estimated = match baseline {
        Some(baseline) => baseline.total(),
        None => estimate_request_tokens(request),
    };
    ContextReport {
        sections,
        baseline,
        total_estimated,
        window,
        free_space: window.map(|window| window.saturating_sub(total_estimated)),
    }
}