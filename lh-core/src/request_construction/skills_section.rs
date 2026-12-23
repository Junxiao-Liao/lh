use crate::prompts::prompt_text;
use crate::skills::SkillCatalog;

const SKILLS_SECTION: &str = include_str!("../../prompts/sections/skills.md");

pub(crate) fn render_skills_section(catalog: &SkillCatalog) -> String {
    let mut lines = vec![prompt_text(SKILLS_SECTION).to_owned()];
    for summary in &catalog.summaries {
        lines.push(format!(
            "- {} ({}): {}",
            summary.name,
            summary.source.as_str(),
            summary.description
        ));
    }
    lines.join("\n")
}
