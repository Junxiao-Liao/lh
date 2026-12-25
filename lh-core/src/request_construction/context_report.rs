use super::SystemSection;
use crate::provider::{
    ModelRequest, Usage, estimate_message_tokens, estimate_request_tokens, estimate_text_tokens,
    estimate_tool_tokens,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextSectionKind {
    AcpSystemPrompt,
    Skills,
    Mcp,
    MemoryIndex,
    Plan,
    AgentPrompt,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContextUsage {
    pub tokens: Option<u64>,
    pub window: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContextReport {
    pub sections: Vec<ContextSection>,
    pub baseline: Option<UsageBaseline>,
    pub total_estimated: u64,
    pub window: Option<u64>,
    pub free_space: Option<u64>,
}

pub(crate) struct ContextReportInput<'a> {
    pub request: &'a ModelRequest,
    pub system: &'a [SystemSection],
    pub baseline: Option<UsageBaseline>,
    pub window: Option<u64>,
}

const SYSTEM_SECTION_KINDS: [ContextSectionKind; 6] = [
    ContextSectionKind::AcpSystemPrompt,
    ContextSectionKind::Skills,
    ContextSectionKind::Mcp,
    ContextSectionKind::MemoryIndex,
    ContextSectionKind::Plan,
    ContextSectionKind::AgentPrompt,
];

pub(crate) fn assemble_context_report(input: &ContextReportInput<'_>) -> ContextReport {
    let ContextReportInput {
        request,
        system,
        baseline,
        window,
    } = *input;
    let system_sections = SYSTEM_SECTION_KINDS
        .into_iter()
        .map(|kind| {
            let texts = || system.iter().filter(move |section| section.kind == kind);
            ContextSection {
                kind,
                present: texts().next().is_some(),
                estimated_tokens: texts()
                    .map(|section| estimate_text_tokens(&section.text))
                    .sum(),
            }
        })
        .filter(|section| section.present || section.kind != ContextSectionKind::AcpSystemPrompt);
    let sections = system_sections
        .chain([
            ContextSection {
                kind: ContextSectionKind::ToolSchemas,
                present: !request.tools.is_empty(),
                estimated_tokens: request.tools.iter().map(estimate_tool_tokens).sum(),
            },
            ContextSection {
                kind: ContextSectionKind::Conversation,
                present: !request.messages.is_empty(),
                estimated_tokens: request.messages.iter().map(estimate_message_tokens).sum(),
            },
        ])
        .collect();
    let total_estimated = baseline.map_or_else(
        || estimate_request_tokens(request),
        |baseline| baseline.total(),
    );
    ContextReport {
        sections,
        baseline,
        total_estimated,
        window,
        free_space: window.map(|window| window.saturating_sub(total_estimated)),
    }
}
