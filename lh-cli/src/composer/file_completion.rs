use std::{
    collections::{HashSet, VecDeque},
    path::{Component, Path, PathBuf},
};

use ignore::gitignore::GitignoreBuilder;
use tokio_util::sync::CancellationToken;

use crate::fuzzy::fuzzy_score;

const MAX_VISITED: usize = 40_000;
const VCS_INTERNALS: &[&str] = &[".git", ".hg", ".svn"];
const HEAVY: &[&str] = &["target", "node_modules", "dist", "build", "__pycache__"];

#[derive(Clone)]
struct PendingDirectory {
    path: PathBuf,
    low_priority: bool,
    probe_boosted: bool,
}

struct FoundPath {
    relative: String,
    low_priority: bool,
}

pub fn complete_files(
    workspace_root: &Path,
    query: &str,
    limit: usize,
    cancellation: &CancellationToken,
) -> Vec<String> {
    if cancellation.is_cancelled() {
        return Vec::new();
    }
    let matcher = root_gitignore(workspace_root);
    let mut high = VecDeque::new();
    let mut low = VecDeque::new();
    let mut queued = HashSet::new();
    if let Some(seed) = probe_seed(workspace_root, query) {
        let seed_low = seed
            .strip_prefix(workspace_root)
            .ok()
            .filter(|relative| !relative.as_os_str().is_empty())
            .is_some_and(|relative| {
                matcher.as_ref().is_some_and(|matcher| {
                    matcher.matched_path_or_any_parents(relative, true).is_ignore()
                }) || relative.components().any(|part| {
                    matches!(part, Component::Normal(name) if name.to_str().is_some_and(|name| HEAVY.contains(&name)))
                })
            });
        enqueue_directory(
            seed,
            seed_low,
            true,
            workspace_root,
            &mut high,
            &mut low,
            &mut queued,
        );
    }
    enqueue_directory(
        workspace_root.to_path_buf(),
        false,
        false,
        workspace_root,
        &mut high,
        &mut low,
        &mut queued,
    );

    let mut found = Vec::new();
    let mut visited = 0usize;
    while visited < MAX_VISITED && !cancellation.is_cancelled() {
        let Some(directory) = high.pop_front().or_else(|| low.pop_front()) else {
            break;
        };
        let Ok(entries) = std::fs::read_dir(&directory.path) else {
            continue;
        };
        for entry in entries.flatten() {
            if cancellation.is_cancelled() {
                return Vec::new();
            }
            visited += 1;
            if visited > MAX_VISITED {
                break;
            }
            let path = entry.path();
            let Ok(relative_path) = path.strip_prefix(workspace_root) else {
                continue;
            };
            let relative = relative_path.to_string_lossy().replace('\\', "/");
            let name = entry.file_name().to_string_lossy().to_string();
            if pruned_name(&name) || pruned_harness_path(&relative) {
                continue;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            let ignored = matcher.as_ref().is_some_and(|matcher| {
                matcher
                    .matched_path_or_any_parents(relative_path, file_type.is_dir())
                    .is_ignore()
            });
            let low_priority = directory.low_priority || ignored || HEAVY.contains(&name.as_str());
            if file_type.is_dir() {
                enqueue_directory(
                    path,
                    low_priority,
                    directory.probe_boosted,
                    workspace_root,
                    &mut high,
                    &mut low,
                    &mut queued,
                );
            } else if file_type.is_file() {
                found.push(FoundPath {
                    relative,
                    low_priority,
                });
            }
        }
    }
    rank_paths(found, &normalize_query(query), limit, cancellation)
}

fn root_gitignore(workspace_root: &Path) -> Option<ignore::gitignore::Gitignore> {
    let mut builder = GitignoreBuilder::new(workspace_root);
    let path = workspace_root.join(".gitignore");
    if path.is_file() {
        builder.add(path);
    }
    builder.build().ok()
}

fn enqueue_directory(
    path: PathBuf,
    low_priority: bool,
    probe_boosted: bool,
    workspace_root: &Path,
    high: &mut VecDeque<PendingDirectory>,
    low: &mut VecDeque<PendingDirectory>,
    queued: &mut HashSet<PathBuf>,
) {
    if !queued.insert(path.clone()) {
        return;
    }
    let directory = PendingDirectory {
        path,
        low_priority,
        probe_boosted,
    };
    if directory.path == workspace_root || probe_boosted || !low_priority {
        high.push_back(directory);
    } else {
        low.push_back(directory);
    }
}

fn pruned_name(name: &str) -> bool {
    VCS_INTERNALS.contains(&name)
}

fn pruned_harness_path(relative: &str) -> bool {
    relative == ".agents/sessions" || relative == ".agents/cache"
}

fn normalize_query(query: &str) -> String {
    let normalized = query.replace('\\', "/");
    normalized
        .strip_prefix("./")
        .unwrap_or(&normalized)
        .to_owned()
}

fn probe_seed(workspace_root: &Path, query: &str) -> Option<PathBuf> {
    let normalized = normalize_query(query);
    let normalized = normalized.as_str();
    if normalized.starts_with('/') || normalized.contains("//") {
        return None;
    }
    let trailing = normalized.ends_with('/');
    let mut components: Vec<&str> = normalized
        .split('/')
        .filter(|component| !component.is_empty() && *component != ".")
        .collect();
    if components
        .iter()
        .any(|component| *component == ".." || pruned_name(component))
    {
        return None;
    }
    if !trailing {
        components.pop()?;
    }
    if components.is_empty() {
        return None;
    }
    let mut probe_relative = String::new();
    for component in &components {
        if !probe_relative.is_empty() {
            probe_relative.push('/');
        }
        probe_relative.push_str(component);
        if pruned_harness_path(&probe_relative) {
            return None;
        }
    }

    let mut current = workspace_root.to_path_buf();
    let mut descended = false;
    for component in components {
        let candidate = current.join(component);
        let Ok(metadata) = std::fs::symlink_metadata(&candidate) else {
            break;
        };
        if metadata.file_type().is_symlink() {
            return None;
        }
        if !metadata.is_dir() {
            break;
        }
        current = candidate;
        descended = true;
    }
    if !descended {
        return None;
    }
    if has_symlink_ancestor(workspace_root, &current) {
        return None;
    }
    Some(current)
}

fn has_symlink_ancestor(workspace_root: &Path, path: &Path) -> bool {
    let mut current = workspace_root.to_path_buf();
    for component in path.strip_prefix(workspace_root).into_iter().flat_map(|path| path.components()) {
        let Component::Normal(part) = component else {
            return true;
        };
        current.push(part);
        let Ok(metadata) = std::fs::symlink_metadata(&current) else {
            return true;
        };
        if metadata.file_type().is_symlink() {
            return true;
        }
    }
    false
}

fn rank_paths(
    paths: Vec<FoundPath>,
    query: &str,
    limit: usize,
    cancellation: &CancellationToken,
) -> Vec<String> {
    if cancellation.is_cancelled() {
        return Vec::new();
    }
    if query.trim().is_empty() {
        let mut paths = paths;
        paths.sort_by(|left, right| {
            left.low_priority
                .cmp(&right.low_priority)
                .then_with(|| left.relative.cmp(&right.relative))
        });
        paths.truncate(limit);
        return paths.into_iter().map(|path| path.relative).collect();
    }
    let mut scored = Vec::new();
    for path in paths {
        if cancellation.is_cancelled() {
            return Vec::new();
        }
        if let Some(score) = fuzzy_score(query, &path.relative) {
            scored.push((
                path.relative,
                score + if path.low_priority { 0 } else { 6 },
            ));
        }
    }
    if cancellation.is_cancelled() {
        return Vec::new();
    }
    scored.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    scored.truncate(limit);
    scored.into_iter().map(|(path, _)| path).collect()
}
