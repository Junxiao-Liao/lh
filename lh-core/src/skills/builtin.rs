use super::{
    frontmatter::parse_skill_markdown,
    types::{SkillDocument, SkillSource, SkillSummary},
};

include!(concat!(env!("OUT_DIR"), "/builtin_skills.rs"));

pub fn builtin_summaries() -> Vec<SkillSummary> {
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

pub fn load_builtin(name: &str) -> Option<SkillDocument> {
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn every_embedded_builtin_skill_follows_standard_skill_frontmatter() {
        assert!(!EMBEDDED_SKILLS.is_empty());
        for (dir_name, markdown) in EMBEDDED_SKILLS {
            let parsed = parse_skill_markdown(dir_name, markdown)
                .unwrap_or_else(|err| panic!("embedded skill {dir_name} invalid: {err}"));
            assert_eq!(
                parsed.name, *dir_name,
                "embedded skill directory {dir_name} must match frontmatter name"
            );
            assert!(
                !parsed.description.is_empty() && parsed.description != *dir_name,
                "embedded skill {dir_name} must declare an explicit description in frontmatter"
            );
            assert!(
                !parsed.body.is_empty(),
                "embedded skill {dir_name} must have a non-empty markdown body"
            );
        }
    }
}
