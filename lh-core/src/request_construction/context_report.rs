use crate::provider::{
    Usage, estimate_message_tokens, estimate_request_tokens, estimate_text_tokens,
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
    pub request: &'a crate::provider::ModelRequest,
    pub acp_system_section_count: usize,
    pub skills_present: bool,
    pub mcp_present: bool,
    pub memory_present: bool,
    pub plan_present: bool,
    pub agent_prompt_present: bool,
    pub baseline: Option<UsageBaseline>,
    pub window: Option<u64>,
}

pub(crate) fn assemble_context_report(input: &ContextReportInput<'_>) -> ContextReport {
    let ContextReportInput {
        request,
        acp_system_section_count,
        skills_present,
        mcp_present,
        memory_present,
        plan_present,
        agent_prompt_present,
        baseline,
        window,
    } = *input;
    let acp_system_tokens = request
        .system
        .iter()
        .take(acp_system_section_count)
        .map(|section| estimate_text_tokens(section))
        .sum();
    let mut system = request.system.iter().skip(acp_system_section_count);
    let mut next_tokens = |present: bool| -> u64 {
        if present {
            system
                .next()
                .map_or(0, |section| estimate_text_tokens(section))
        } else {
            0
        }
    };
    let agent_prompt_tokens = next_tokens(agent_prompt_present);
    let skills_tokens = next_tokens(skills_present);
    let mcp_tokens = next_tokens(mcp_present);
    let memory_tokens = next_tokens(memory_present);
    let plan_tokens = next_tokens(plan_present);
    let tool_tokens: u64 = request.tools.iter().map(estimate_tool_tokens).sum();
    let conversation_tokens: u64 = request.messages.iter().map(estimate_message_tokens).sum();
    let mut sections = Vec::new();
    if acp_system_section_count > 0 {
        sections.push(ContextSection {
            kind: ContextSectionKind::AcpSystemPrompt,
            present: true,
            estimated_tokens: acp_system_tokens,
        });
    }
    sections.extend([
        ContextSection {
            kind: ContextSectionKind::Skills,
            present: skills_present,
            estimated_tokens: skills_tokens,
        },
        ContextSection {
            kind: ContextSectionKind::Mcp,
            present: mcp_present,
            estimated_tokens: mcp_tokens,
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
            kind: ContextSectionKind::AgentPrompt,
            present: agent_prompt_present,
            estimated_tokens: agent_prompt_tokens,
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
    ]);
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
