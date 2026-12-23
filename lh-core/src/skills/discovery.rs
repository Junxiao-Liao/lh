use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use crate::project_state::{
    canonicalize_clean, legacy_project_skills_directory, project_skills_directory,
    user_agents_skills_directory, user_skills_directory,
};

use super::{
    builtin::{builtin_summaries, load_builtin},
    frontmatter::parse_skill_markdown,
    types::{SkillCatalog, SkillDiagnostic, SkillDocument, SkillSource, SkillSummary},
};

pub(crate) fn discover(
    workspace_root: &Path,
    current_dir: Option<&Path>,
    home: Option<&Path>,
) -> SkillCatalog {
    let mut summaries = Vec::new();
    let mut diagnostics = Vec::new();
    let mut seen = HashSet::new();
    let mut scanned_dirs = HashSet::new();

    for directory in project_directories(workspace_root, current_dir, home) {
        for root in [
            project_skills_directory(&directory),
            legacy_project_skills_directory(&directory),
        ] {
            scan_deduplicated(
                &root,
                SkillSource::Project,
                &mut scanned_dirs,
                &mut seen,
                &mut summaries,
                &mut diagnostics,
            );
        }
    }
    if let Some(home) = home {
        for root in [
            user_skills_directory(home),
            user_agents_skills_directory(home),
        ] {
            scan_deduplicated(
                &root,
                SkillSource::User,
                &mut scanned_dirs,
                &mut seen,
                &mut summaries,
                &mut diagnostics,
            );
        }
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

pub(crate) fn load_skill(
    workspace_root: &Path,
    current_dir: Option<&Path>,
    home: Option<&Path>,
    name: &str,
) -> Option<SkillDocument> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let catalog = discover(workspace_root, current_dir, home);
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

fn project_directories(
    workspace_root: &Path,
    current_dir: Option<&Path>,
    home: Option<&Path>,
) -> Vec<PathBuf> {
    let canonical_home =
        home.map(|path| canonicalize_clean(path).unwrap_or_else(|_| path.to_path_buf()));
    let canonical_workspace =
        canonicalize_clean(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
    let mut directories = Vec::new();

    if let Some(cwd) = current_dir {
        let canonical_cwd = canonicalize_clean(cwd).unwrap_or_else(|_| cwd.to_path_buf());
        if canonical_cwd.starts_with(&canonical_workspace) {
            let mut current = Some(canonical_cwd);
            while let Some(directory) = current {
                let is_workspace = directory == canonical_workspace;
                let parent = directory.parent().map(Path::to_path_buf);
                directories.push(directory);
                if is_workspace {
                    break;
                }
                current = parent;
            }
        } else {
            directories.push(canonical_cwd);
        }
    }
    directories.push(canonical_workspace.clone());

    let mut ancestors = Vec::new();
    let mut current = canonical_workspace.parent();
    while let Some(directory) = current {
        if Some(directory) == canonical_home.as_deref() {
            break;
        }
        ancestors.push(directory.to_path_buf());
        current = directory.parent();
    }
    let outermost = ancestors
        .iter()
        .enumerate()
        .filter(|(_, directory)| {
            directory.join(".git").exists() || directory.join("AGENTS.md").is_file()
        })
        .map(|(index, _)| index)
        .next_back();
    if let Some(outermost) = outermost {
        directories.extend(ancestors.into_iter().take(outermost + 1));
    }
    directories
}

fn scan_deduplicated(
    root: &Path,
    source: SkillSource,
    scanned_dirs: &mut HashSet<PathBuf>,
    seen: &mut HashSet<String>,
    summaries: &mut Vec<SkillSummary>,
    diagnostics: &mut Vec<SkillDiagnostic>,
) {
    let key = canonicalize_clean(root).unwrap_or_else(|_| root.to_path_buf());
    if scanned_dirs.insert(key) {
        scan_directory(root, source, seen, summaries, diagnostics);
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
        let dir_name = directory.file_name().map_or_else(
            || directory.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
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
