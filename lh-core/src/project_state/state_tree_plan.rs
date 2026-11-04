use std::path::{Path, PathBuf};

pub(crate) const ROOT_MARKER: &str = "AGENTS.md";

pub(crate) const AGENTS_DIR: &str = ".agents";
pub(crate) const SESSIONS_DIR: &str = "sessions";
const GITIGNORE: &str = ".gitignore";
const PRIVATE_DIRECTORIES: [&str; 3] = [SESSIONS_DIR, "permissions", "cache"];
const PRIVATE_IGNORE_CONTENTS: &str = "*\n";
const AGENTS_IGNORE_CONTENTS: &str = ".gitignore\nconfig.db*\n";

pub(crate) struct IgnoreFile {
    pub(crate) path: PathBuf,
    pub(crate) contents: &'static str,
}

pub(crate) struct StatePlan {
    pub(crate) workspace_root: PathBuf,
    pub(crate) agents: PathBuf,
    pub(crate) directories: Vec<PathBuf>,
    pub(crate) ignore_files: Vec<IgnoreFile>,
}

impl StatePlan {
    /// Describes the state tree for `workspace_root` without touching the filesystem.
    pub(crate) fn for_root(workspace_root: &Path) -> Self {
        let agents = workspace_root.join(AGENTS_DIR);
        let private: Vec<PathBuf> = PRIVATE_DIRECTORIES
            .into_iter()
            .map(|name| agents.join(name))
            .collect();
        let directories = std::iter::once(agents.clone())
            .chain(private.iter().cloned())
            .collect();
        let ignore_files = private
            .iter()
            .map(|directory| IgnoreFile {
                path: directory.join(GITIGNORE),
                contents: PRIVATE_IGNORE_CONTENTS,
            })
            .chain([IgnoreFile {
                path: agents.join(GITIGNORE),
                contents: AGENTS_IGNORE_CONTENTS,
            }])
            .collect();
        Self {
            workspace_root: workspace_root.to_path_buf(),
            agents,
            directories,
            ignore_files,
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn plan_lists_agents_and_its_private_directories() {
        let plan = StatePlan::for_root(Path::new("/project"));
        assert_eq!(plan.agents, Path::new("/project/.agents"));
        assert_eq!(
            plan.directories,
            [
                "/project/.agents",
                "/project/.agents/sessions",
                "/project/.agents/permissions",
                "/project/.agents/cache"
            ]
            .map(PathBuf::from)
        );
    }

    #[test]
    fn plan_self_ignores_private_directories_and_the_config_database() {
        let plan = StatePlan::for_root(Path::new("/project"));
        let files: Vec<(&Path, &str)> = plan
            .ignore_files
            .iter()
            .map(|file| (file.path.as_path(), file.contents))
            .collect();
        assert_eq!(
            files,
            [
                (Path::new("/project/.agents/sessions/.gitignore"), "*\n"),
                (Path::new("/project/.agents/permissions/.gitignore"), "*\n"),
                (Path::new("/project/.agents/cache/.gitignore"), "*\n"),
                (
                    Path::new("/project/.agents/.gitignore"),
                    ".gitignore\nconfig.db*\n"
                ),
            ]
        );
    }
}
