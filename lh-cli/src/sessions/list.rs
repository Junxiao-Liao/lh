use std::path::Path;

use lh_core::api::session::SessionListing;

pub async fn load(workspace_root: &Path) -> Vec<SessionListing> {
    lh_core::bootstrap::list_sessions(workspace_root).await
}
