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

#[derive(Clone, Debug, Default)]
pub struct SavedPermissions {
    pub entries: Vec<GrantEntry>,
    pub problems: Vec<String>,
}

impl SavedPermissions {
    fn add<Row>(
        &mut self,
        rows: Result<Vec<Row>, impl std::fmt::Display>,
        entry_of: impl Fn(&Row) -> GrantEntry,
    ) {
        match rows {
            Ok(rows) => self.entries.extend(rows.iter().map(entry_of)),
            Err(error) => self.problems.push(error.to_string()),
        }
    }
}

pub async fn load_grants(
    project: &ProjectGrantStore,
    trust: &TrustStore,
    session: Option<&SessionGrants>,
    workspace_root: &Path,
) -> SavedPermissions {
    let in_scope = |scope| move |row: &GrantRow| grant_entry(row, scope, workspace_root);
    let mut saved = SavedPermissions::default();
    saved.add(project.grants().await, in_scope(StoredGrantScope::Project));
    saved.add(trust.list().await, |record| GrantEntry {
        target: GrantTarget::Trust(record.name.clone()),
        scope: StoredGrantScope::Project,
        label: trust_label(record),
    });
    if let Some(session) = session {
        saved.add(session.grants().await, in_scope(StoredGrantScope::Session));
    }
    saved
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
