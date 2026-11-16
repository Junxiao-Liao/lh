//! Loading the session list for the picker. The I/O boundary over core's
//! bounded listing; no full histories are read.

use std::path::Path;

use lh_core::SessionListing;

pub async fn load(workspace_root: &Path) -> Vec<SessionListing> {
    lh_core::bootstrap::list_sessions(workspace_root).await
}