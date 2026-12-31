use std::path::Path;

use super::{
    database_copy::copy_database,
    legacy_read_only::legacy_project_config_database,
    roots::{ProjectStatePaths, UserStateRoots},
    state_error::{StateError, path_exists},
    upgrade_lock::with_upgrade_lock,
};

pub(super) fn import_old_project_settings(
    workspace_root: &Path,
    project: &ProjectStatePaths,
    roots: &UserStateRoots,
) -> Result<(), StateError> {
    let source = legacy_project_config_database(workspace_root);
    let destination = project.config_database();
    let is_pending = || Ok(source.exists() && !path_exists(&destination)?);
    if !is_pending()? {
        return Ok(());
    }
    with_upgrade_lock(roots, || {
        if !is_pending()? {
            return Ok(());
        }
        copy_database(&source, &destination).map_err(|error| StateError::ImportProjectState {
            from: source.clone(),
            to: destination.clone(),
            source: error,
        })
    })
}
