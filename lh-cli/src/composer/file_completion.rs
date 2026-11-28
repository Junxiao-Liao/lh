use std::path::Path;

use crate::fuzzy::fuzzy_score;

const MAX_VISITED: usize = 20_000;
const SKIP_DIRS: &[&str] = &[
    ".git",
    ".agents",
    "target",
    "node_modules",
    ".hg",
    ".svn",
    "dist",
    "build",
    "__pycache__",
];

pub fn complete_files(workspace_root: &Path, query: &str, limit: usize) -> Vec<String> {
    let ignored = load_root_gitignore(workspace_root);
    let mut all_paths = Vec::new();
    let mut visited = 0usize;
    let mut pending = vec![workspace_root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            if visited > MAX_VISITED {
                break;
            }
            let path = entry.path();
            let Ok(relative) = path.strip_prefix(workspace_root) else {
                continue;
            };
            let relative_text = relative.to_string_lossy().replace('\\', "/");
            let name = entry.file_name().to_string_lossy().to_string();
            if is_ignored(&name, &relative_text, &ignored) {
                continue;
            }
            if path.is_dir() {
                if !SKIP_DIRS.contains(&name.as_str()) && !name.starts_with('.') {
                    pending.push(path);
                }
            } else {
                all_paths.push(relative_text);
            }
        }
        if visited > MAX_VISITED {
            break;
        }
    }
    if query.trim().is_empty() {
        all_paths.sort();
        all_paths.truncate(limit);
        return all_paths;
    }
    let mut scored: Vec<(String, i32)> = all_paths
        .into_iter()
        .filter_map(|path| fuzzy_score(query, &path).map(|score| (path, score)))
        .collect();
    scored.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    scored.truncate(limit);
    scored.into_iter().map(|(path, _)| path).collect()
}

fn load_root_gitignore(workspace_root: &Path) -> Vec<String> {
    let Ok(content) = std::fs::read_to_string(workspace_root.join(".gitignore")) else {
        return Vec::new();
    };
    content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#') && !line.starts_with('!'))
        .map(|line| line.trim_start_matches('/').trim_end_matches('/').to_owned())
        .filter(|line| !line.is_empty() && !line.contains('*'))
        .collect()
}

fn is_ignored(name: &str, relative: &str, patterns: &[String]) -> bool {
    patterns
        .iter()
        .any(|pattern| pattern == name || pattern == relative || relative.starts_with(&format!("{pattern}/")))
}
