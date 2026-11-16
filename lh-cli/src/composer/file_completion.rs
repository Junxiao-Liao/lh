//! Bounded workspace file completion for the composer's `@` menu. The walk is
//! capped in visited entries and results so a large tree never stalls input;
//! harness and dependency directories are skipped.

use std::path::Path;

const MAX_VISITED: usize = 5000;
const SKIP_DIRS: &[&str] = &[".git", ".agents", "target", "node_modules", ".hg", ".svn"];

pub fn complete_files(workspace_root: &Path, prefix: &str, limit: usize) -> Vec<String> {
    let needle = prefix.to_ascii_lowercase();
    let mut results = Vec::new();
    let mut visited = 0;
    let mut pending = vec![workspace_root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            if visited > MAX_VISITED || results.len() >= limit {
                return results;
            }
            let path = entry.path();
            let Ok(relative) = path.strip_prefix(workspace_root) else {
                continue;
            };
            let relative_text = relative.to_string_lossy().replace('\\', "/");
            let name = entry.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                if !SKIP_DIRS.contains(&name.as_str()) && !name.starts_with('.') {
                    pending.push(path);
                }
            } else if needle.is_empty() || relative_text.to_ascii_lowercase().contains(&needle) {
                results.push(relative_text);
            }
        }
    }
    results.sort();
    results
}