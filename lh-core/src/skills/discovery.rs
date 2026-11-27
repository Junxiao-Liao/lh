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
