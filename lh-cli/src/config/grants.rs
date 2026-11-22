//! Grant listing and revocation over the core stores. The listing reads decoded
//! grant records, not storage columns, so a command grant shows its argument
//! prefix rather than an encoded key.

use lh_core::{GrantColumns, GrantId, GrantKind, ProjectGrantStore, SessionGrants, StoredGrantScope};

#[derive(Clone, Debug)]
pub struct GrantEntry {
    pub id: GrantId,
    pub scope: StoredGrantScope,
    pub label: String,
}

pub fn scope_label(scope: StoredGrantScope) -> &'static str {
    match scope {
        StoredGrantScope::Project => "project",
        StoredGrantScope::Session => "session",
    }
}

pub async fn load_grants(project: &ProjectGrantStore, session: &SessionGrants) -> Vec<GrantEntry> {
    let mut entries = load_project_grants(project).await;
    if let Ok(rows) = session.grants().await {
        entries.extend(rows.into_iter().map(|row| GrantEntry {
            id: row.id,
            scope: StoredGrantScope::Session,
            label: grant_label(&row.columns),
        }));
    }
    entries
}

pub async fn load_project_grants(project: &ProjectGrantStore) -> Vec<GrantEntry> {
    let mut entries = Vec::new();
    if let Ok(rows) = project.grants().await {
        entries.extend(rows.into_iter().map(|row| GrantEntry {
            id: row.id,
            scope: StoredGrantScope::Project,
            label: grant_label(&row.columns),
        }));
    }
    entries
}

pub async fn revoke_grant(
    project: &ProjectGrantStore,
    session: &SessionGrants,
    entry: &GrantEntry,
) -> Result<(), String> {
    match entry.scope {
        StoredGrantScope::Project => project
            .revoke(entry.id)
            .await
            .map_err(|error| error.to_string()),
        StoredGrantScope::Session => session
            .revoke(entry.id)
            .await
            .map_err(|error| error.to_string()),
    }
}

pub fn grant_label(columns: &GrantColumns) -> String {
    match columns.kind {
        GrantKind::Command => format!(
            "command: {} {} ({})",
            columns.program.as_deref().unwrap_or(""),
            columns.argument_prefix.as_deref().unwrap_or(""),
            columns.path_scope.as_deref().unwrap_or("")
        ),
        GrantKind::Path => format!("path: {}", columns.path_scope.as_deref().unwrap_or("")),
        GrantKind::PathWrite => format!(
            "path-write: {}",
            columns.path_scope.as_deref().unwrap_or("")
        ),
        GrantKind::Egress => format!("egress: {}", columns.host.as_deref().unwrap_or("")),
        GrantKind::SubagentModel => format!(
            "subagent model: {} -> {}",
            columns.agent.as_deref().unwrap_or(""),
            columns.model.as_deref().unwrap_or("")
        ),
        GrantKind::SubagentWrite => format!(
            "subagent write: {} (policy {})",
            columns.agent.as_deref().unwrap_or(""),
            columns.revision.as_deref().unwrap_or("")
        ),
        GrantKind::WorkflowScript => format!(
            "workflow script: {}",
            columns.digest.as_deref().unwrap_or("")
        ),
        GrantKind::WorkflowFanout => "workflow fan-out: always allowed".to_owned(),
    }
}