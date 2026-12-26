use std::path::Path;

use rust_i18n::t;

use lh_core::api::extensions::{TrustRecord, TrustStore};
use lh_core::api::tools::{GrantId, GrantRow, ProjectGrantStore, SessionGrants, StoredGrantScope};

use crate::approval::describe_saved_permission;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GrantTarget {
    Grant(GrantId),
    Trust(String),
}

#[derive(Clone, Debug)]
pub struct GrantEntry {
    pub target: GrantTarget,
    pub scope: StoredGrantScope,
    pub label: String,
}

pub fn scope_label(scope: StoredGrantScope) -> &'static str {
    match scope {
        StoredGrantScope::Project => "project",
        StoredGrantScope::Session => "session",
    }
}

pub async fn load_grants(
    project: &ProjectGrantStore,
    trust: &TrustStore,
    session: &SessionGrants,
    workspace_root: &Path,
) -> Vec<GrantEntry> {
    let mut entries = load_project_grants(project, trust, workspace_root).await;
    if let Ok(rows) = session.grants().await {
        entries.extend(
            rows.iter()
                .map(|row| grant_entry(row, StoredGrantScope::Session, workspace_root)),
        );
    }
    entries
}

pub async fn load_project_grants(
    project: &ProjectGrantStore,
    trust: &TrustStore,
    workspace_root: &Path,
) -> Vec<GrantEntry> {
    let mut entries = Vec::new();
    if let Ok(rows) = project.grants().await {
        entries.extend(
            rows.iter()
                .map(|row| grant_entry(row, StoredGrantScope::Project, workspace_root)),
        );
    }
    if let Ok(records) = trust.list().await {
        entries.extend(records.into_iter().map(|record| GrantEntry {
            target: GrantTarget::Trust(record.name.clone()),
            scope: StoredGrantScope::Project,
            label: trust_label(&record),
        }));
    }
    entries
}

pub async fn revoke_grant(
    project: &ProjectGrantStore,
    trust: &TrustStore,
    session: Option<&SessionGrants>,
    entry: &GrantEntry,
) -> Result<(), String> {
    match (&entry.target, entry.scope) {
        (GrantTarget::Trust(name), _) => trust
            .revoke(name)
            .await
            .map(|_| ())
            .map_err(|error| error.to_string()),
        (GrantTarget::Grant(id), StoredGrantScope::Project) => {
            project.revoke(*id).await.map_err(|error| error.to_string())
        }
        (GrantTarget::Grant(id), StoredGrantScope::Session) => match session {
            Some(session) => session.revoke(*id).await.map_err(|error| error.to_string()),
            None => Err(t!(super::strings::GRANT_NO_SESSION).to_string()),
        },
    }
}

pub(super) fn trust_label(record: &TrustRecord) -> String {
    let short_len = record.source_hash.len().min(12);
    t!(
        super::strings::GRANT_TRUST,
        name = record.name.as_str(),
        hash = &record.source_hash[..short_len]
    )
    .to_string()
}

fn grant_entry(row: &GrantRow, scope: StoredGrantScope, workspace_root: &Path) -> GrantEntry {
    let label = row.key().map_or_else(
        || t!(super::strings::GRANT_UNREADABLE).to_string(),
        |key| describe_saved_permission(&key, workspace_root),
    );
    GrantEntry {
        target: GrantTarget::Grant(row.id),
        scope,
        label,
    }
}
