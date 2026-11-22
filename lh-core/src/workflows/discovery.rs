//! Workflow discovery: single-file Lua scripts under the user data directory
//! (always loadable) and the project's `.agents/workflows/` (project trust).
//! A user-owned script wins a name collision with a project script.

use std::path::{Path, PathBuf};

use super::{error::WorkflowsError, script::WorkflowOrigin};

#[derive(Clone)]
pub struct WorkflowFile {
    pub name: String,
    pub path: PathBuf,
    pub origin: WorkflowOrigin,
}

pub fn discover(home: &Path, workspace_root: &Path) -> Vec<WorkflowFile> {
    let mut files: Vec<WorkflowFile> = Vec::new();
    let user_directory = crate::project_state::user_data_directory(home).join("workflows");
    let project_directory = crate::project_state::project_agents_directory(workspace_root)
        .join("workflows");
    for (directory, origin) in [
        (user_directory, WorkflowOrigin::User),
        (project_directory, WorkflowOrigin::Project),
    ] {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|extension| extension == "lua")
                && let Some(name) = path.file_stem().and_then(|stem| stem.to_str())
                && !name.is_empty()
                && !files.iter().any(|file| file.name == name)
            {
                files.push(WorkflowFile {
                    name: name.to_owned(),
                    path,
                    origin,
                });
            }
        }
    }
    files.sort_by(|left, right| left.name.cmp(&right.name));
    files
}

pub fn read_source(file: &WorkflowFile) -> Result<String, WorkflowsError> {
    std::fs::read_to_string(&file.path).map_err(|error| WorkflowsError::Discovery {
        name: file.name.clone(),
        detail: error.to_string(),
    })
}