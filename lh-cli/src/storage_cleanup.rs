use std::path::Path;

use lh_core::api::{
    config::Configuration,
    storage::{maybe_run_throttled_gc, resolve_storage_policy},
};

use crate::engine::now_ms;

pub(crate) fn spawn_storage_cleanup(
    workspace_root: &Path,
    home: &Path,
    configuration: &Configuration,
) {
    let workspace_root = workspace_root.to_path_buf();
    let home = home.to_path_buf();
    let Ok(policy) = resolve_storage_policy(configuration) else {
        return;
    };
    tokio::spawn(async move {
        let _ = maybe_run_throttled_gc(&workspace_root, &home, policy, now_ms()).await;
    });
}
