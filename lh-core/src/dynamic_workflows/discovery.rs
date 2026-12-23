use std::path::{Path, PathBuf};

use crate::project_state::{
    global_dynamic_workflows_directory, legacy_project_dynamic_workflows_directory,
    project_dynamic_workflows_directory,
};

use super::{error::DynamicWorkflowsError, script::DynamicWorkflowOrigin};

#[derive(Clone)]
pub struct DynamicWorkflowFile {
    pub name: String,
    pub path: PathBuf,
    pub origin: DynamicWorkflowOrigin,
}

pub fn discover(home: &Path, workspace_root: &Path) -> Vec<DynamicWorkflowFile> {
    let mut files: Vec<DynamicWorkflowFile> = Vec::new();
    let sources = [
        (
            project_dynamic_workflows_directory(workspace_root),
            DynamicWorkflowOrigin::Project,
        ),
        (
            legacy_project_dynamic_workflows_directory(workspace_root),
            DynamicWorkflowOrigin::Project,
        ),
        (
            global_dynamic_workflows_directory(home),
            DynamicWorkflowOrigin::User,
        ),
    ];
    for (directory, origin) in sources {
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
    files.sort_by(|left, right| left.name.cmp(&right.name));
    files
}

pub fn read_source(file: &DynamicWorkflowFile) -> Result<String, DynamicWorkflowsError> {
    std::fs::read_to_string(&file.path).map_err(|error| DynamicWorkflowsError::Discovery {
        name: file.name.clone(),
        detail: error.to_string(),
    })
}
