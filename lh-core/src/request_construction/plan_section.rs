use crate::prompts::prompt_text;
use crate::session_plan::PlanEntry;

const PLAN_SECTION: &str = include_str!("../../prompts/sections/plan.md");

pub(super) fn render_plan_section(entries: &[PlanEntry]) -> String {
    let mut section = prompt_text(PLAN_SECTION).to_owned();
    for entry in entries {
        section.push_str(&format!(
            "\n- [{}] ({}) {}",
            entry.status.as_str(),
            entry.priority.as_str(),
            entry.content
        ));
    }
    section
}
