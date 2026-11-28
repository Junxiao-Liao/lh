use lh_core::{
    CopyResult, InstallRecord, InstallScope, InstallSourceKind, ListedExtension, SyncEntry,
};
use rust_i18n::t;

use super::{
    cli_parse::HelpTopic,
    strings::{
        COPIED_FORK, COPIED_OVERRIDE, COPY_USAGE, DIFF_EMPTY, DIFF_USAGE, INSTALLED,
        INSTALL_USAGE, LIST_USAGE, NONE, PROJECT_HEADING, REMOVED, REMOVE_USAGE, REVERTED,
        REVERT_USAGE, SYNC_EMPTY, SYNC_USAGE, USAGE, USER_HEADING,
    },
};

pub fn format_help(topic: HelpTopic) -> String {
    let key = match topic {
        HelpTopic::Main => crate::strings::USAGE,
        HelpTopic::Resume => crate::strings::RESUME_USAGE,
        HelpTopic::Install => INSTALL_USAGE,
        HelpTopic::List => LIST_USAGE,
        HelpTopic::Remove => REMOVE_USAGE,
        HelpTopic::Ext => USAGE,
        HelpTopic::ExtCopy => COPY_USAGE,
        HelpTopic::ExtSync => SYNC_USAGE,
        HelpTopic::ExtDiff => DIFF_USAGE,
        HelpTopic::ExtRevert => REVERT_USAGE,
        HelpTopic::Exec => crate::strings::EXEC_USAGE,
        HelpTopic::Acp => crate::strings::ACP_USAGE,
        HelpTopic::Update => crate::update::strings::UPDATE_USAGE,
        HelpTopic::Uninstall => crate::update::strings::UNINSTALL_USAGE,
    };
    t!(key).to_string()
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

pub fn format_copied(result: &CopyResult) -> String {
    if result.is_override {
        t!(
            COPIED_OVERRIDE,
            name = result.name.as_str(),
            scope = result.scope.as_str(),
            path = result.directory.display().to_string()
        )
        .to_string()
    } else {
        t!(
            COPIED_FORK,
            name = result.name.as_str(),
            source = result.source_name.as_str(),
            scope = result.scope.as_str(),
            path = result.directory.display().to_string()
        )
        .to_string()
    }
}

pub fn format_synced(entries: &[SyncEntry], scope: InstallScope) -> String {
    if entries.is_empty() {
        return t!(SYNC_EMPTY, scope = scope.as_str()).to_string();
    }
    entries
        .iter()
        .map(|entry| {
            let status = if entry.changed { "updated" } else { "up to date" };
            let commit_detail = match (&entry.previous_commit, &entry.current_commit) {
                (Some(prev), Some(curr)) if prev != curr => {
                    format!(" ({} -> {})", short_hash(prev), short_hash(curr))
                }
                (_, Some(curr)) => format!(" ({})", short_hash(curr)),
                _ => String::new(),
            };
            let override_note = if entry.has_override {
                " [local override kept; run `lh ext diff` to inspect upstream changes]"
            } else {
                ""
            };
            format!(
                "{} ({}): {}{commit_detail} from {}{override_note}",
                entry.name,
                entry.scope.as_str(),
                status,
                entry.source_spec
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn format_diff(diff: &str) -> String {
    if diff.is_empty() {
        t!(DIFF_EMPTY).to_string()
    } else {
        diff.to_owned()
    }
}

pub fn format_reverted(name: &str, scope: InstallScope) -> String {
    t!(REVERTED, name = name, scope = scope.as_str()).to_string()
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
    if entry.is_override {
        header.push_str(" [override]");
    }
    if let Some(winner) = &entry.shadowed_by {
        header.push_str(&format!(" [shadowed by {winner}]"));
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
