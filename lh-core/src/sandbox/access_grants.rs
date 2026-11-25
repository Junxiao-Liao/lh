use std::path::PathBuf;

#[async_trait::async_trait]
pub trait AccessGrants: Send + Sync {
    async fn readable_paths(&self) -> Vec<PathBuf>;
    async fn harness_write(&self) -> bool;
    async fn egress_hosts(&self) -> Vec<String>;
}