use lh_core::{InstallRecord, InstallScope, InstallSourceKind, ListedExtension, ScaffoldPlan};
use rust_i18n::t;

use super::strings::{INSTALLED, NONE, PROJECT_HEADING, REMOVED, SCAFFOLDED, USER_HEADING};

pub fn format_scaffolded(plan: &ScaffoldPlan) -> String {
    t!(
        SCAFFOLDED,
        name = plan.name.as_str(),
        path = plan.directory.display().to_string()
    )
    .to_string()
}

pub fn format_installed(record: &InstallRecord) -> String {
    let detail = match record.source_kind {
        InstallSourceKind::Git => match &record.git_commit {
            Some(commit) => format!("{} ({})", record.source_spec, short_hash(commit)),
            None => record.source_spec.clone(),
        },
        InstallSourceKind::Local => record.source_spec.clone(),
    };
    t!(
        INSTALLED,
        name = record.extension_name.as_str(),
        scope = record.scope.as_str(),
        source = detail.as_str()
    )
    .to_string()
}

pub fn format_removed(name: &str, scope: InstallScope) -> String {
    t!(REMOVED, name = name, scope = scope.as_str()).to_string()
}

pub fn format_listed(extensions: &[ListedExtension]) -> String {
    if extensions.is_empty() {
        return t!(NONE).to_string();
    }
    let user: Vec<&ListedExtension> = extensions
        .iter()
        .filter(|entry| entry.scope == InstallScope::User)
        .collect();
    let project: Vec<&ListedExtension> = extensions
        .iter()
        .filter(|entry| entry.scope == InstallScope::Project)
        .collect();
    let mut lines = Vec::new();
    if !user.is_empty() {
        lines.push(t!(USER_HEADING).to_string());
        for entry in user {
            push_entry(&mut lines, entry);
        }
    }
    if !project.is_empty() {
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push(t!(PROJECT_HEADING).to_string());
        for entry in project {
            push_entry(&mut lines, entry);
        }
    }
    lines.join("\n")
}

fn push_entry(lines: &mut Vec<String>, entry: &ListedExtension) {
    let mut header = format!("  {}", entry.name);
    if let Some(version) = &entry.version {
        header.push(' ');
        header.push_str(version);
    }
    if let Some(trusted) = entry.trusted {
        header.push_str(if trusted { " [trusted]" } else { " [untrusted]" });
    }
    if let Some(error) = &entry.manifest_error {
        header.push_str(&format!(" (invalid manifest: {error})"));
    }
    lines.push(header);
    match &entry.provenance {
        Some(record) => {
            let provenance = match record.source_kind {
                InstallSourceKind::Git => match &record.git_commit {
                    Some(commit) => format!("{} ({})", record.source_spec, short_hash(commit)),
                    None => record.source_spec.clone(),
                },
                InstallSourceKind::Local => record.source_spec.clone(),
            };
            lines.push(format!("    source: {provenance}"));
        }
        None => {
            lines.push(format!("    path: {}", entry.directory.display()));
        }
    }
}

fn short_hash(hash: &str) -> &str {
    let len = hash.len().min(12);
    &hash[..len]
}
