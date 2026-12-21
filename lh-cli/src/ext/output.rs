use std::io::IsTerminal;

use lh_core::{
    CopyResult, InstallRecord, InstallScope, InstallSourceKind, ListedExtension, SyncEntry,
    VerifyReport,
};
use rust_i18n::t;

use crate::cli_ui;

use super::strings::{
    COPIED_FORK, COPIED_OVERRIDE, CREATED, DIFF_EMPTY, INSTALLED, NONE, PROJECT_HEADING, REMOVED,
    REVERTED, SYNC_EMPTY, USER_HEADING,
};

fn stdout_styled() -> bool {
    cli_ui::colors_enabled(std::io::stdout().is_terminal())
}

pub fn format_installed(record: &InstallRecord) -> String {
    let detail = match record.source_kind {
        InstallSourceKind::Git => match &record.git_commit {
            Some(commit) => format!("{} ({})", record.source_spec, short_hash(commit)),
            None => record.source_spec.clone(),
        },
        InstallSourceKind::Local => record.source_spec.clone(),
    };
    let text = t!(
        INSTALLED,
        name = record.extension_name.as_str(),
        scope = record.scope.as_str(),
        source = detail.as_str()
    )
    .to_string();
    cli_ui::format_ok(&text, stdout_styled())
}

pub fn format_created(plan: &lh_core::ScaffoldPlan, scope: InstallScope) -> String {
    let text = t!(
        CREATED,
        name = plan.name.as_str(),
        scope = scope.as_str(),
        path = plan.directory.display().to_string()
    )
    .to_string();
    cli_ui::format_ok(&text, stdout_styled())
}

pub fn format_removed(name: &str, scope: InstallScope) -> String {
    let text = t!(REMOVED, name = name, scope = scope.as_str()).to_string();
    cli_ui::format_ok(&text, stdout_styled())
}

pub fn format_copied(result: &CopyResult) -> String {
    let text = if result.is_override {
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
    };
    cli_ui::format_ok(&text, stdout_styled())
}

pub fn format_synced(entries: &[SyncEntry], scope: InstallScope) -> String {
    format_synced_with_style(entries, scope, stdout_styled())
}

fn format_synced_with_style(entries: &[SyncEntry], scope: InstallScope, styled: bool) -> String {
    if entries.is_empty() {
        return cli_ui::format_note(&t!(SYNC_EMPTY, scope = scope.as_str()), styled);
    }
    let max_name_width = entries
        .iter()
        .map(|entry| entry.name.chars().count())
        .max()
        .unwrap_or(0);
    entries
        .iter()
        .map(|entry| {
            let status = if entry.changed {
                "updated"
            } else {
                "up to date"
            };
            let commit_detail = match (&entry.previous_commit, &entry.current_commit) {
                (Some(prev), Some(curr)) if prev != curr => {
                    format!(" ({} -> {})", short_hash(prev), short_hash(curr))
                }
                (_, Some(curr)) => format!(" ({})", short_hash(curr)),
                _ => String::new(),
            };
            let padded_name = format!("{:<width$}", entry.name, width = max_name_width);
            let summary = format!(
                "{padded_name} ({}): {status}{commit_detail} from {}",
                entry.scope.as_str(),
                entry.source_spec
            );
            let mut line = if entry.changed {
                cli_ui::format_ok(&summary, styled)
            } else {
                cli_ui::format_note(&summary, styled)
            };
            if entry.has_override {
                let warning = cli_ui::format_warn(
                    "local override kept; run `lh ext diff` to inspect upstream changes",
                    styled,
                );
                line.push_str("\n  ");
                line.push_str(&warning);
            }
            line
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
    let text = t!(REVERTED, name = name, scope = scope.as_str()).to_string();
    cli_ui::format_ok(&text, stdout_styled())
}

pub fn format_listed(extensions: &[ListedExtension]) -> String {
    format_listed_with_style(extensions, stdout_styled())
}

fn format_listed_with_style(extensions: &[ListedExtension], styled: bool) -> String {
    if extensions.is_empty() {
        let empty = t!(NONE).to_string();
        let hint = cli_ui::format_note(
            "Run 'lh install official' to install official providers and web tools.",
            styled,
        );
        return format!("{empty}\n{hint}");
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
        push_group(&mut lines, &t!(USER_HEADING), &user, styled);
    }
    if !project.is_empty() {
        if !lines.is_empty() {
            lines.push(String::new());
        }
        push_group(&mut lines, &t!(PROJECT_HEADING), &project, styled);
    }
    lines.join("\n")
}

fn push_group(lines: &mut Vec<String>, heading: &str, entries: &[&ListedExtension], styled: bool) {
    lines.push(cli_ui::format_heading(heading, styled));
    let max_label_width = entries
        .iter()
        .map(|entry| entry_label_width(entry))
        .max()
        .unwrap_or(0);
    for entry in entries {
        push_entry(lines, entry, max_label_width, styled);
    }
}

fn entry_label_width(entry: &ListedExtension) -> usize {
    entry.name.chars().count()
        + entry
            .version
            .as_ref()
            .map_or(0, |version| 1 + version.chars().count())
}

fn push_entry(
    lines: &mut Vec<String>,
    entry: &ListedExtension,
    max_label_width: usize,
    styled: bool,
) {
    let label = match &entry.version {
        Some(version) => format!(
            "{} {}",
            cli_ui::format_heading(&entry.name, styled),
            cli_ui::format_muted(version, styled)
        ),
        None => cli_ui::format_heading(&entry.name, styled),
    };
    let mut header = format!("  {label}");
    let badges = collect_badges(entry, styled);
    if !badges.is_empty() {
        let pad = max_label_width.saturating_sub(entry_label_width(entry)) + 2;
        header.push_str(&" ".repeat(pad));
        header.push_str(&badges.join(" "));
    }
    lines.push(header);
    let meta_line = match &entry.provenance {
        Some(record) => {
            let provenance = match record.source_kind {
                InstallSourceKind::Git => match &record.git_commit {
                    Some(commit) => format!("{} ({})", record.source_spec, short_hash(commit)),
                    None => record.source_spec.clone(),
                },
                InstallSourceKind::Local => record.source_spec.clone(),
            };
            format!("source: {provenance}")
        }
        None => format!("path: {}", entry.directory.display()),
    };
    lines.push(format!("    {}", cli_ui::format_muted(&meta_line, styled)));
}

fn collect_badges(entry: &ListedExtension, styled: bool) -> Vec<String> {
    let mut badges = Vec::new();
    if entry.is_override {
        badges.push(cli_ui::format_tone("36", "[override]", styled));
    }
    if let Some(winner) = &entry.shadowed_by {
        badges.push(cli_ui::format_tone(
            "33",
            &format!("[shadowed by {winner}]"),
            styled,
        ));
    }
    if let Some(trusted) = entry.trusted {
        let (code, text) = if trusted {
            ("32", "[trusted]")
        } else {
            ("33", "[untrusted]")
        };
        badges.push(cli_ui::format_tone(code, text, styled));
    }
    if let Some(error) = &entry.manifest_error {
        badges.push(cli_ui::format_tone(
            "31",
            &format!("(invalid manifest: {error})"),
            styled,
        ));
    }
    badges
}

pub fn format_verified(report: &VerifyReport) -> String {
    let styled = stdout_styled();
    let mut lines = vec![cli_ui::format_ok(
        &format!(
            "verified {} {} ({})",
            report.name,
            report.version,
            report.directory.display()
        ),
        styled,
    )];
    push_named_list(&mut lines, "primitives", &report.primitives);
    push_named_list(&mut lines, "kinds", &report.kinds);
    push_named_list(&mut lines, "tools", &report.tools);
    push_named_list(&mut lines, "commands", &report.commands);
    push_named_list(&mut lines, "hooks", &report.hooks);
    push_named_list(&mut lines, "catalog readers", &report.catalog_readers);
    if let Some(provider) = &report.provider_id {
        lines.push(format!("  provider: {provider}"));
    }
    push_named_list(&mut lines, "config keys", &report.config_keys);
    push_named_list(&mut lines, "secrets", &report.secrets);
    lines.join("\n")
}

fn push_named_list(lines: &mut Vec<String>, label: &str, values: &[String]) {
    if values.is_empty() {
        return;
    }
    lines.push(format!("  {label}: {}", values.join(", ")));
}

pub fn format_inspected(
    entry: &ListedExtension,
    files: &[String],
    manifest: Option<&str>,
) -> String {
    let styled = stdout_styled();
    let mut lines = Vec::new();
    let label = match &entry.version {
        Some(version) => format!("{} {}", entry.name, version),
        None => entry.name.clone(),
    };
    let mut header = cli_ui::format_heading(&label, styled);
    let badges = collect_badges(entry, styled);
    if !badges.is_empty() {
        header.push(' ');
        header.push_str(&badges.join(" "));
    }
    lines.push(header);
    lines.push(format!("  scope: {}", entry.scope.as_str()));
    lines.push(format!("  directory: {}", entry.directory.display()));
    if let Some(record) = &entry.provenance {
        let provenance = match record.source_kind {
            InstallSourceKind::Git => match &record.git_commit {
                Some(commit) => format!("{} ({})", record.source_spec, short_hash(commit)),
                None => record.source_spec.clone(),
            },
            InstallSourceKind::Local => record.source_spec.clone(),
        };
        lines.push(format!("  source: {provenance}"));
    }
    if !files.is_empty() {
        lines.push("  files:".to_owned());
        for file in files {
            lines.push(format!("    {file}"));
        }
    }
    if let Some(manifest) = manifest {
        lines.push("  extension.toml:".to_owned());
        for line in manifest.lines() {
            lines.push(format!("    {line}"));
        }
    }
    lines.join("\n")
}

fn short_hash(hash: &str) -> &str {
    let len = hash.len().min(12);
    &hash[..len]
}
