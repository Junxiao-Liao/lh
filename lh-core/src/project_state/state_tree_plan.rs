use std::path::{Path, PathBuf};

pub(crate) const ROOT_MARKER: &str = "AGENTS.md";

pub(crate) const AGENTS_DIR: &str = ".agents";
pub(crate) const SESSIONS_DIR: &str = "sessions";
const GITIGNORE: &str = ".gitignore";
const PRIVATE_DIRECTORIES: [&str; 2] = [SESSIONS_DIR, "cache"];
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
