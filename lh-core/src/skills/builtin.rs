use super::{
    frontmatter::parse_skill_markdown,
    types::{SkillDocument, SkillSource, SkillSummary},
};

include!(concat!(env!("OUT_DIR"), "/builtin_skills.rs"));

pub(super) fn builtin_summaries() -> Vec<SkillSummary> {
    EMBEDDED_SKILLS
        .iter()
        .filter_map(|(dir_name, markdown)| {
            let parsed = parse_skill_markdown(dir_name, markdown).ok()?;
            Some(SkillSummary {
                name: parsed.name,
                description: parsed.description,
                source: SkillSource::Builtin,
                path: None,
            })
        })
        .collect()
}

pub(super) fn load_builtin(name: &str) -> Option<SkillDocument> {
    EMBEDDED_SKILLS.iter().find_map(|(dir_name, markdown)| {
        let parsed = parse_skill_markdown(dir_name, markdown).ok()?;
        (parsed.name == name).then_some(SkillDocument {
            summary: SkillSummary {
                name: parsed.name,
                description: parsed.description,
                source: SkillSource::Builtin,
                path: None,
            },
            body: parsed.body,
        })
    })
}
