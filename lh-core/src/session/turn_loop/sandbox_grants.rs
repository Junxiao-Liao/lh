//! The grant-reader adapter: the sandbox supervisor reads stored access grants
//! through the narrow `AccessGrants` capability, implemented here over the
//! approval stores. The session feature owns the adapter so the sandbox never
//! reaches into the approval stores directly.

use std::path::PathBuf;

use crate::{
    project_state::project_agents_directory,
    sandbox::AccessGrants,
    tools::{GrantKey, ProjectGrantStore, SessionGrants, StoredGrantScope},
};

pub struct SandboxGrantReader {
    session: SessionGrants,
    project: ProjectGrantStore,
    workspace_root: PathBuf,
}

impl SandboxGrantReader {
    pub fn new(
        session: SessionGrants,
        project: ProjectGrantStore,
        workspace_root: PathBuf,
    ) -> Self {
        Self {
            session,
            project,
            workspace_root,
        }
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

    async fn harness_write(&self) -> bool {
        let agents = project_agents_directory(&self.workspace_root);
        self.records().await.into_iter().any(|key| match key {
            GrantKey::PathWrite { path } => path.starts_with(&agents),
            _ => false,
        })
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