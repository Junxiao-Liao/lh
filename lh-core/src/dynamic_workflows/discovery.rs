use std::{
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
};

use crate::project_state::{
    global_dynamic_workflows_directory, legacy_project_dynamic_workflows_directory,
    project_dynamic_workflows_directory, write_new_file,
};

use super::{
    error::DynamicWorkflowsError,
    script::{DynamicWorkflowOrigin, script_description},
};

const MOST_BYTES_WITH_DESCRIPTION: u64 = 4_096;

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

pub(super) fn read_description(file: &DynamicWorkflowFile) -> Option<String> {
    if !std::fs::metadata(&file.path).ok()?.is_file() {
        return None;
    }
    let mut beginning = Vec::new();
    std::fs::File::open(&file.path)
        .ok()?
        .take(MOST_BYTES_WITH_DESCRIPTION)
        .read_to_end(&mut beginning)
        .ok()?;
    script_description(&String::from_utf8_lossy(&beginning))
}

pub fn read_source(file: &DynamicWorkflowFile) -> Result<String, DynamicWorkflowsError> {
    std::fs::read_to_string(&file.path).map_err(|error| DynamicWorkflowsError::Discovery {
        name: file.name.clone(),
        detail: error.to_string(),
    })
}

pub fn save_script(
    home: &Path,
    workspace_root: &Path,
    name: &str,
    script: &str,
) -> Result<PathBuf, DynamicWorkflowsError> {
    let is_usable = !name.is_empty()
        && name
            .chars()
            .all(|character| character.is_alphanumeric() || matches!(character, '-' | '_'));
    if !is_usable {
        return Err(DynamicWorkflowsError::UnusableName {
            name: name.to_owned(),
        });
    }
    let name_taken = || DynamicWorkflowsError::NameTaken {
        name: name.to_owned(),
    };
    let is_taken = discover(home, workspace_root)
        .iter()
        .any(|file| file.name.to_lowercase() == name.to_lowercase());
    if is_taken {
        return Err(name_taken());
    }
    let path = global_dynamic_workflows_directory(home).join(format!("{name}.lua"));
    write_new_file(&path, script.as_bytes()).map_err(|error| match error.kind() {
        ErrorKind::AlreadyExists => name_taken(),
        _ => DynamicWorkflowsError::Save {
            path: path.clone(),
            detail: error.to_string(),
        },
    })?;
    Ok(path)
}
