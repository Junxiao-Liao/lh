use std::{
    collections::{HashSet, VecDeque},
    path::{Component, Path, PathBuf},
};

use ignore::gitignore::GitignoreBuilder;
use tokio_util::sync::CancellationToken;

use crate::fuzzy::FuzzyMatcher;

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

struct DirectoryQueue {
    high: VecDeque<PendingDirectory>,
    low: VecDeque<PendingDirectory>,
    queued: HashSet<PathBuf>,
}

impl DirectoryQueue {
    fn new() -> Self {
        Self {
            high: VecDeque::new(),
            low: VecDeque::new(),
            queued: HashSet::new(),
        }
    }

    fn enqueue(&mut self, workspace_root: &Path, directory: PendingDirectory) {
        if !self.queued.insert(directory.path.clone()) {
            return;
        }
        if directory.path == workspace_root || directory.probe_boosted || !directory.low_priority {
            self.high.push_back(directory);
        } else {
            self.low.push_back(directory);
        }
    }

    fn pop(&mut self) -> Option<PendingDirectory> {
        self.high.pop_front().or_else(|| self.low.pop_front())
    }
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
    let mut queue = DirectoryQueue::new();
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
        queue.enqueue(
            workspace_root,
            PendingDirectory {
                path: seed,
                low_priority: seed_low,
                probe_boosted: true,
            },
        );
    }
    queue.enqueue(
        workspace_root,
        PendingDirectory {
            path: workspace_root.to_path_buf(),
            low_priority: false,
            probe_boosted: false,
        },
    );

    let mut found = Vec::new();
    let mut visited = 0usize;
    while visited < MAX_VISITED && !cancellation.is_cancelled() {
        let Some(directory) = queue.pop() else {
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
            if pruned_name(&name) {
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
                queue.enqueue(
                    workspace_root,
                    PendingDirectory {
                        path,
                        low_priority,
                        probe_boosted: directory.probe_boosted,
                    },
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

fn pruned_name(name: &str) -> bool {
    VCS_INTERNALS.contains(&name)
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
    for component in path
        .strip_prefix(workspace_root)
        .into_iter()
        .flat_map(|path| path.components())
    {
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
    let mut matcher = FuzzyMatcher::new(query);
    let mut scored = Vec::new();
    for path in paths {
        if cancellation.is_cancelled() {
            return Vec::new();
        }
        if let Some(score) = matcher.score(&path.relative) {
            scored.push((path.relative, score + if path.low_priority { 0 } else { 6 }));
        }
    }
    if cancellation.is_cancelled() {
        return Vec::new();
    }
    scored.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    scored.truncate(limit);
    scored.into_iter().map(|(path, _)| path).collect()
}
