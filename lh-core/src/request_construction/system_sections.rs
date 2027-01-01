use super::{ContextSectionKind, plan_section::render_plan_section};
use crate::{
    prompts::{prompt_text, render_template},
    session_plan::PlanEntry,
};

const CURRENT_DATE_SECTION: &str = include_str!("../../prompts/sections/current_date.md");

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SystemSection {
    pub kind: ContextSectionKind,
    pub text: String,
}

pub(crate) struct SystemSources<'a> {
    pub current_date: &'a str,
    pub agent_prompt: Option<&'a str>,
    pub client_sections: &'a [String],
    pub skills: Option<&'a str>,
    pub mcp: Option<&'a str>,
    pub plan: &'a [PlanEntry],
}

pub(crate) fn render_system_sections(sources: &SystemSources<'_>) -> Vec<SystemSection> {
    let given = |kind, text: Option<&str>| {
        text.map(|text| SystemSection {
            kind,
            text: text.to_owned(),
        })
    };
    let current_date = render_template(
        prompt_text(CURRENT_DATE_SECTION),
        &[("date", sources.current_date)],
    );
    let plan = (!sources.plan.is_empty()).then(|| render_plan_section(sources.plan));
    let client_sections = sources
        .client_sections
        .iter()
        .map(|text| given(ContextSectionKind::AcpSystemPrompt, Some(text)));
    [
        given(ContextSectionKind::AgentPrompt, sources.agent_prompt),
        given(ContextSectionKind::AgentPrompt, Some(current_date.as_str())),
    ]
    .into_iter()
    .chain(client_sections)
    .chain([
        given(ContextSectionKind::Skills, sources.skills),
        given(ContextSectionKind::Mcp, sources.mcp),
        given(ContextSectionKind::Plan, plan.as_deref()),
    ])
    .flatten()
    .collect()
}
