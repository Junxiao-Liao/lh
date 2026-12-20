use crate::skills::SkillCatalog;

pub fn render_skills_section(catalog: &SkillCatalog) -> String {
    let mut lines = vec!["Skills (load with the skill tool):".to_owned()];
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
