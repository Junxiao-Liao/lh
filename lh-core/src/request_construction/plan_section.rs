use rust_i18n::t;

use super::strings::PLAN_SECTION;
use crate::session_plan::PlanEntry;

pub fn render_plan_section(entries: &[PlanEntry]) -> String {
    let mut section = t!(PLAN_SECTION).to_string();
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
