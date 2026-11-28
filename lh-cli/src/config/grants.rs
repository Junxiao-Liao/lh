use lh_core::{
    GrantColumns, GrantId, GrantKind, ProjectGrantStore, SessionGrants, StoredGrantScope,
    TrustRecord, TrustStore,
};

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
) -> Vec<GrantEntry> {
    let mut entries = load_project_grants(project, trust).await;
    if let Ok(rows) = session.grants().await {
        entries.extend(rows.into_iter().map(|row| GrantEntry {
            target: GrantTarget::Grant(row.id),
            scope: StoredGrantScope::Session,
            label: grant_label(&row.columns),
        }));
    }
    entries
}

pub async fn load_project_grants(
    project: &ProjectGrantStore,
    trust: &TrustStore,
) -> Vec<GrantEntry> {
    let mut entries = Vec::new();
    if let Ok(rows) = project.grants().await {
        entries.extend(rows.into_iter().map(|row| GrantEntry {
            target: GrantTarget::Grant(row.id),
            scope: StoredGrantScope::Project,
            label: grant_label(&row.columns),
        }));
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
        (GrantTarget::Grant(id), StoredGrantScope::Project) => project
            .revoke(*id)
            .await
            .map_err(|error| error.to_string()),
        (GrantTarget::Grant(id), StoredGrantScope::Session) => match session {
            Some(session) => session
                .revoke(*id)
                .await
                .map_err(|error| error.to_string()),
            None => Err("no active session for session grants".to_owned()),
        },
    }
}

pub fn trust_label(record: &TrustRecord) -> String {
    let short_len = record.source_hash.len().min(12);
    format!("trust: {} ({})", record.name, &record.source_hash[..short_len])
}

pub fn grant_label(columns: &GrantColumns) -> String {
    match columns.kind {
        GrantKind::Command => {
            let program = columns.program.as_deref().unwrap_or("").trim();
            let prefix = columns.argument_prefix.as_deref().unwrap_or("").trim();
            let path = columns.path_scope.as_deref().unwrap_or("").trim();
            let mut label = format!("command: {program}");
            if !prefix.is_empty() {
                label.push(' ');
                label.push_str(prefix);
            }
            if !path.is_empty() {
                label.push_str(&format!(" ({path})"));
            }
            label
        }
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
