use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use crate::project_state::{project_skills_directory, user_skills_directory};

use super::{
    builtin::{builtin_summaries, load_builtin},
    frontmatter::parse_skill_markdown,
    types::{SkillCatalog, SkillDiagnostic, SkillDocument, SkillSource, SkillSummary},
};

pub fn discover(workspace_root: &Path, home: Option<&Path>) -> SkillCatalog {
    let mut summaries = Vec::new();
    let mut diagnostics = Vec::new();
    let mut seen = HashSet::new();

    scan_directory(
        &project_skills_directory(workspace_root),
        SkillSource::Project,
        &mut seen,
        &mut summaries,
        &mut diagnostics,
    );
    if let Some(home) = home {
        scan_directory(
            &user_skills_directory(home),
            SkillSource::User,
            &mut seen,
            &mut summaries,
            &mut diagnostics,
        );
    }
    for summary in builtin_summaries() {
        if seen.insert(summary.name.clone()) {
            summaries.push(summary);
        }
    }
    summaries.sort_by(|left, right| left.name.cmp(&right.name));
    SkillCatalog {
        summaries,
        diagnostics,
    }
}

pub fn load_skill(
    workspace_root: &Path,
    home: Option<&Path>,
    name: &str,
) -> Option<SkillDocument> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let catalog = discover(workspace_root, home);
    let summary = catalog
        .summaries
        .into_iter()
        .find(|entry| entry.name == trimmed)?;
    match summary.source {
        SkillSource::Builtin => load_builtin(trimmed),
        SkillSource::Project | SkillSource::User => {
            let path = summary.path.as_ref()?;
            let text = fs::read_to_string(path).ok()?;
            let parsed = parse_skill_markdown(&summary.name, &text).ok()?;
            Some(SkillDocument {
                summary,
                body: parsed.body,
            })
        }
    }
}

fn scan_directory(
    root: &Path,
    source: SkillSource,
    seen: &mut HashSet<String>,
    summaries: &mut Vec<SkillSummary>,
    diagnostics: &mut Vec<SkillDiagnostic>,
) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.is_dir()
                && !path
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with('.'))
        })
        .collect();
    dirs.sort();

    for directory in dirs {
        let skill_file = directory.join("SKILL.md");
        if !skill_file.is_file() {
            continue;
        }
        let dir_name = directory
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| directory.display().to_string());
        let text = match fs::read_to_string(&skill_file) {
            Ok(text) => text,
            Err(error) => {
                diagnostics.push(SkillDiagnostic {
                    path: skill_file,
                    detail: error.to_string(),
                });
                continue;
            }
        };
        let parsed = match parse_skill_markdown(&dir_name, &text) {
            Ok(parsed) => parsed,
            Err(detail) => {
                diagnostics.push(SkillDiagnostic {
                    path: skill_file,
                    detail,
                });
                continue;
            }
        };
        if seen.insert(parsed.name.clone()) {
            summaries.push(SkillSummary {
                name: parsed.name,
                description: parsed.description,
                source,
                path: Some(skill_file),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use std::{
        fs,
        sync::atomic::{AtomicU64, Ordering},
        time::{SystemTime, UNIX_EPOCH},
    };

    use super::*;

    static NEXT_ID: AtomicU64 = AtomicU64::new(0);

    fn temp_root(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "lh-skills-{tag}-{}-{nanos}-{serial}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn discovers_builtin_and_filesystem_skills_with_precedence_and_isolation() {
        let base = temp_root("precedence");
        let workspace = base.join("project");
        let home = base.join("home");

        let user_custom = home.join(".local/share/lh/skills/custom");
        fs::create_dir_all(&user_custom).unwrap();
        fs::write(
            user_custom.join("SKILL.md"),
            "---\nname: custom\ndescription: User skill\n---\nUser body\n",
        )
        .unwrap();

        let project_custom = workspace.join(".agents/skills/custom");
        fs::create_dir_all(&project_custom).unwrap();
        fs::write(
            project_custom.join("SKILL.md"),
            "---\nname: custom\ndescription: Project skill\n---\nProject body\n",
        )
        .unwrap();

        let fallback_desc = workspace.join(".agents/skills/no-desc");
        fs::create_dir_all(&fallback_desc).unwrap();
        fs::write(fallback_desc.join("SKILL.md"), "Just body text\n").unwrap();

        let malformed = workspace.join(".agents/skills/broken");
        fs::create_dir_all(&malformed).unwrap();
        fs::write(
            malformed.join("SKILL.md"),
            "---\nnot valid frontmatter\n---\nbody\n",
        )
        .unwrap();

        let catalog = discover(&workspace, Some(&home));
        assert_eq!(catalog.diagnostics.len(), 1);
        assert!(
            catalog
                .summaries
                .iter()
                .any(|s| s.name == "extension-authoring" && s.source == SkillSource::Builtin)
        );
        let custom = catalog.summaries.iter().find(|s| s.name == "custom").unwrap();
        assert_eq!(custom.source, SkillSource::Project);
        assert_eq!(custom.description, "Project skill");

        let fallback = catalog.summaries.iter().find(|s| s.name == "no-desc").unwrap();
        assert_eq!(fallback.description, "no-desc");

        let loaded = load_skill(&workspace, Some(&home), "custom").unwrap();
        assert_eq!(loaded.body, "Project body");

        let builtin = load_skill(&workspace, Some(&home), "extension-authoring").unwrap();
        assert!(builtin.body.contains("extension.toml"));
        assert!(builtin.body.contains("verify"));

        let _ = fs::remove_dir_all(&base);
    }
}
