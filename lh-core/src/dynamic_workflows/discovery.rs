use std::path::{Path, PathBuf};

use super::{error::DynamicWorkflowsError, script::DynamicWorkflowOrigin};

#[derive(Clone)]
pub struct DynamicWorkflowFile {
    pub name: String,
    pub path: PathBuf,
    pub origin: DynamicWorkflowOrigin,
}

pub fn discover(home: &Path, workspace_root: &Path) -> Vec<DynamicWorkflowFile> {
    let mut files: Vec<DynamicWorkflowFile> = Vec::new();
    let user_parent = crate::project_state::user_data_directory(home);
    let project_parent = crate::project_state::project_agents_directory(workspace_root);
    for (parent, origin) in [
        (user_parent, DynamicWorkflowOrigin::User),
        (project_parent, DynamicWorkflowOrigin::Project),
    ] {
        let _ = crate::project_state::migrate_directory(&parent, "workflows", "dynamic_workflows");
        for directory in [parent.join("dynamic_workflows"), parent.join("workflows")] {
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
                    files.push(DynamicWorkflowFile {
                        name: name.to_owned(),
                        path,
                        origin,
                    });
                }
            }
        }
    }
    files.sort_by(|left, right| left.name.cmp(&right.name));
    files
}

pub fn read_source(file: &DynamicWorkflowFile) -> Result<String, DynamicWorkflowsError> {
    std::fs::read_to_string(&file.path).map_err(|error| DynamicWorkflowsError::Discovery {
        name: file.name.clone(),
        detail: error.to_string(),
    })
}
