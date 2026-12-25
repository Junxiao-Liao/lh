use super::{
    ContextSectionKind, memory_section::render_memory_section, plan_section::render_plan_section,
};
use crate::{project_memory::MemoryIndex, session_plan::PlanEntry};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SystemSection {
    pub kind: ContextSectionKind,
    pub text: String,
}

pub(crate) struct SystemSources<'a> {
    pub agent_prompt: Option<&'a str>,
    pub client_sections: &'a [String],
    pub skills: Option<&'a str>,
    pub mcp: Option<&'a str>,
    pub memory: &'a MemoryIndex,
    pub plan: &'a [PlanEntry],
}

pub(crate) fn render_system_sections(sources: &SystemSources<'_>) -> Vec<SystemSection> {
    let given = |kind, text: Option<&str>| {
        text.map(|text| SystemSection {
            kind,
            text: text.to_owned(),
        })
    };
    let memory = (!sources.memory.is_empty()).then(|| render_memory_section(sources.memory));
    let plan = (!sources.plan.is_empty()).then(|| render_plan_section(sources.plan));
    let client_sections = sources
        .client_sections
        .iter()
        .map(|text| given(ContextSectionKind::AcpSystemPrompt, Some(text)));
    std::iter::once(given(ContextSectionKind::AgentPrompt, sources.agent_prompt))
        .chain(client_sections)
        .chain([
            given(ContextSectionKind::Skills, sources.skills),
            given(ContextSectionKind::Mcp, sources.mcp),
            given(ContextSectionKind::MemoryIndex, memory.as_deref()),
            given(ContextSectionKind::Plan, plan.as_deref()),
        ])
        .flatten()
        .collect()
}
