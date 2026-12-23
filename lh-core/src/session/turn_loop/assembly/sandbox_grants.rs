use std::path::PathBuf;

use crate::{
    sandbox::AccessGrants,
    tools::{GrantKey, ProjectGrantStore, SessionGrants, StoredGrantScope},
};

pub(crate) struct SandboxGrantReader {
    session: SessionGrants,
    project: ProjectGrantStore,
}

impl SandboxGrantReader {
    pub(crate) fn new(session: SessionGrants, project: ProjectGrantStore) -> Self {
        Self { session, project }
    }

    async fn records(&self) -> Vec<GrantKey> {
        let mut keys = Vec::new();
        for row in self.session.grants().await.unwrap_or_default() {
            if let Ok(record) = GrantKey::from_row(&row, StoredGrantScope::Session) {
                keys.push(record.key);
            }
        }
        for row in self.project.grants().await.unwrap_or_default() {
            if let Ok(record) = GrantKey::from_row(&row, StoredGrantScope::Project) {
                keys.push(record.key);
            }
        }
        keys
    }
}

#[async_trait::async_trait]
impl AccessGrants for SandboxGrantReader {
    async fn readable_paths(&self) -> Vec<PathBuf> {
        self.records()
            .await
            .into_iter()
            .filter_map(|key| match key {
                GrantKey::Path { path } => Some(path),
                _ => None,
            })
            .collect()
    }

    async fn egress_hosts(&self) -> Vec<String> {
        self.records()
            .await
            .into_iter()
            .filter_map(|key| match key {
                GrantKey::Egress { host } => Some(host),
                _ => None,
            })
            .collect()
    }
}
