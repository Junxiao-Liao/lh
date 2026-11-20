//! The narrow grant-reader capability the composition root installs. The
//! supervisor reads the stored access grants to build the guest's mount plan
//! and egress allowlist; it reaches them only through this trait, never through
//! the approval stores directly.

use std::path::PathBuf;

#[async_trait::async_trait]
pub trait AccessGrants: Send + Sync {
    /// Resolved host paths approved for reading (session and project scopes).
    async fn readable_paths(&self) -> Vec<PathBuf>;
    /// Whether a harness-state write grant is active for this session.
    async fn harness_write(&self) -> bool;
    /// Hosts approved for egress (session and project scopes).
    async fn egress_hosts(&self) -> Vec<String>;
}