use std::path::PathBuf;

#[async_trait::async_trait]
pub(crate) trait AccessGrants: Send + Sync {
    async fn readable_paths(&self) -> Vec<PathBuf>;
    async fn egress_hosts(&self) -> Vec<String>;
}
