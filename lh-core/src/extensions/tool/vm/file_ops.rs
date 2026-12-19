use std::{
    fs,
    path::{Component, Path, PathBuf},
};

use crate::{
    extensions::install::{
        InstallScope, InstallStore, locate_extension, scope_directory, scope_overrides_directory,
        validate_extension_name,
    },
    project_state::write_atomic,
    tools::{
        Action, Decision, ExecutionLocation, PathReadAction, PathWriteAction, ToolCallContext,
    },
};

const MAX_VM_EXTENSION_FILE_BYTES: u64 = 1024 * 1024;

pub async fn read_extension_file(
    workspace_root: &Path,
    home: &Path,
    name: &str,
    relative_file: &str,
    scope: Option<InstallScope>,
    context: &ToolCallContext<'_>,
) -> Result<String, String> {
    let (directory, _, _) = locate_extension(workspace_root, home, name, scope)
        .ok_or_else(|| format!("extension {name} was not found"))?;
    let target = resolve_confined_file(&directory, relative_file)?;
    let action = Action::PathRead(PathReadAction {
        path: target.clone(),
        location: ExecutionLocation::Host,
    });
    if let Decision::Denied { reason } = context
        .approval
        .authorize(&action, context.call_entry, context.now)
        .await
    {
        return Err(format!("read denied: {reason}"));
    }
    let metadata = fs::symlink_metadata(&target)
        .map_err(|error| format!("cannot stat {}: {error}", target.display()))?;
    if metadata.file_type().is_symlink() {
        return Err(format!("symlinks are forbidden: {}", target.display()));
    }
    if !metadata.is_file() {
        return Err(format!("not a regular file: {}", target.display()));
    }
    if metadata.len() > MAX_VM_EXTENSION_FILE_BYTES {
        return Err(format!(
            "file {} exceeds {} byte limit",
            target.display(),
            MAX_VM_EXTENSION_FILE_BYTES
        ));
    }
    fs::read_to_string(&target)
        .map_err(|error| format!("failed to read {}: {error}", target.display()))
}

#[allow(clippy::too_many_arguments)]
pub async fn write_extension_file(
    workspace_root: &Path,
    home: &Path,
    name: &str,
    relative_file: &str,
    content: &str,
    scope: Option<InstallScope>,
    user_store: &InstallStore,
    project_store: &InstallStore,
    context: &ToolCallContext<'_>,
) -> Result<String, String> {
    let validated_name = validate_extension_name(name.trim()).map_err(|error| error.to_string())?;
    let (directory, resolved_scope, is_override) =
        locate_extension(workspace_root, home, &validated_name, scope)
            .ok_or_else(|| format!("extension {validated_name} was not found"))?;
    if !is_override {
        let store = match resolved_scope {
            InstallScope::User => user_store,
            InstallScope::Project => project_store,
        };
        let has_provenance = store
            .find_by_name_or_source(&validated_name)
            .await
            .map_err(|error| error.to_string())?
            .is_some();
        if has_provenance {
            return Err(format!(
                "extension {validated_name} in {} scope was installed from an upstream source; run action \"copy\" first to create an editable override in {}",
                resolved_scope.as_str(),
                scope_overrides_directory(workspace_root, home, resolved_scope).display()
            ));
        }
    }
    let expected_root = if is_override {
        scope_overrides_directory(workspace_root, home, resolved_scope).join(&validated_name)
    } else {
        scope_directory(workspace_root, home, resolved_scope).join(&validated_name)
    };
    if directory != expected_root {
        return Err(format!(
            "refused write outside extension root {}",
            expected_root.display()
        ));
    }
    let target = resolve_confined_file(&directory, relative_file)?;
    let action = Action::PathWrite(PathWriteAction {
        path: target.clone(),
        location: ExecutionLocation::Host,
    });
    if let Decision::Denied { reason } = context
        .approval
        .authorize(&action, context.call_entry, context.now)
        .await
    {
        return Err(format!("write denied: {reason}"));
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("failed to create directory {}: {error}", parent.display()))?;
    }
    write_atomic(&target, content.as_bytes())
        .map_err(|error| format!("failed to write {}: {error}", target.display()))?;
    Ok(format!("wrote {}", target.display()))
}

fn resolve_confined_file(root: &Path, relative_file: &str) -> Result<PathBuf, String> {
    let trimmed = relative_file.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err("file must be a non-empty relative path".to_owned());
    }
    let relative = Path::new(trimmed);
    if relative.is_absolute()
        || relative.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(format!(
            "file path {trimmed} escapes the extension directory"
        ));
    }
    let target = root.join(relative);
    let mut current = root.to_path_buf();
    for component in relative.components() {
        current.push(component);
        if let Ok(meta) = fs::symlink_metadata(&current)
            && meta.file_type().is_symlink()
        {
            return Err(format!("symlinks are forbidden: {}", current.display()));
        }
    }
    Ok(target)
}
