use std::io::IsTerminal;

use lh_core::{
    CopyResult, InstallRecord, InstallScope, InstallSourceKind, ListedExtension, SyncEntry,
    VerifyReport,
};
use rust_i18n::t;

use crate::cli_ui;

use super::strings::{
    BADGE_INVALID_MANIFEST, BADGE_OVERRIDE, BADGE_SHADOWED, BADGE_TRUSTED, BADGE_UNTRUSTED,
    COPIED_FORK, COPIED_OVERRIDE, CREATED, DIFF_EMPTY, INSPECT_DIRECTORY_LINE,
    INSPECT_FILES_HEADING, INSPECT_MANIFEST_HEADING, INSPECT_SCOPE_LINE, INSTALLED,
    LIST_EMPTY_HINT, NONE, PATH_LINE, PROJECT_HEADING, REMOVED, REVERTED, SOURCE_LINE, SYNC_EMPTY,
    SYNC_OVERRIDE_KEPT, SYNC_STATUS_CURRENT, SYNC_STATUS_UPDATED, SYNC_SUMMARY, USER_HEADING,
    VERIFIED_HEADER, VERIFY_LABEL_CATALOG_READERS, VERIFY_LABEL_COMMANDS, VERIFY_LABEL_CONFIG_KEYS,
    VERIFY_LABEL_HOOKS, VERIFY_LABEL_KINDS, VERIFY_LABEL_PRIMITIVES, VERIFY_LABEL_SECRETS,
    VERIFY_LABEL_TOOLS, VERIFY_PROVIDER_LINE,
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
                t!(SYNC_STATUS_UPDATED).to_string()
            } else {
                t!(SYNC_STATUS_CURRENT).to_string()
            };
            let commit_detail = match (&entry.previous_commit, &entry.current_commit) {
                (Some(prev), Some(curr)) if prev != curr => {
                    format!(" ({} -> {})", short_hash(prev), short_hash(curr))
                }
                (_, Some(curr)) => format!(" ({})", short_hash(curr)),
                _ => String::new(),
            };
            let padded_name = format!("{:<width$}", entry.name, width = max_name_width);
            let summary = t!(
                SYNC_SUMMARY,
                name = padded_name.as_str(),
                scope = entry.scope.as_str(),
                status = status.as_str(),
                commit = commit_detail.as_str(),
                source = entry.source_spec.as_str()
            )
            .to_string();
            let mut line = if entry.changed {
                cli_ui::format_ok(&summary, styled)
            } else {
                cli_ui::format_note(&summary, styled)
            };
            if entry.has_override {
                let warning = cli_ui::format_warn(t!(SYNC_OVERRIDE_KEPT).as_ref(), styled);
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
        let hint = cli_ui::format_note(t!(LIST_EMPTY_HINT).as_ref(), styled);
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
            t!(SOURCE_LINE, source = provenance.as_str()).to_string()
        }
        None => t!(PATH_LINE, path = entry.directory.display().to_string()).to_string(),
    };
    lines.push(format!("    {}", cli_ui::format_muted(&meta_line, styled)));
}

fn collect_badges(entry: &ListedExtension, styled: bool) -> Vec<String> {
    let mut badges = Vec::new();
    if entry.is_override {
        badges.push(cli_ui::format_tone(
            "36",
            t!(BADGE_OVERRIDE).as_ref(),
            styled,
        ));
    }
    if let Some(winner) = &entry.shadowed_by {
        badges.push(cli_ui::format_tone(
            "33",
            t!(BADGE_SHADOWED, winner = winner.as_str()).as_ref(),
            styled,
        ));
    }
    if let Some(trusted) = entry.trusted {
        let (code, text) = if trusted {
            ("32", t!(BADGE_TRUSTED))
        } else {
            ("33", t!(BADGE_UNTRUSTED))
        };
        badges.push(cli_ui::format_tone(code, text.as_ref(), styled));
    }
    if let Some(error) = &entry.manifest_error {
        badges.push(cli_ui::format_tone(
            "31",
            t!(BADGE_INVALID_MANIFEST, error = error.as_str()).as_ref(),
            styled,
        ));
    }
    badges
}

pub fn format_verified(report: &VerifyReport) -> String {
    let styled = stdout_styled();
    let mut lines = vec![cli_ui::format_ok(
        t!(
            VERIFIED_HEADER,
            name = report.name.as_str(),
            version = report.version.as_str(),
            path = report.directory.display().to_string()
        )
        .as_ref(),
        styled,
    )];
    push_named_list(
        &mut lines,
        t!(VERIFY_LABEL_PRIMITIVES).as_ref(),
        &report.primitives,
    );
    push_named_list(&mut lines, t!(VERIFY_LABEL_KINDS).as_ref(), &report.kinds);
    push_named_list(&mut lines, t!(VERIFY_LABEL_TOOLS).as_ref(), &report.tools);
    push_named_list(
        &mut lines,
        t!(VERIFY_LABEL_COMMANDS).as_ref(),
        &report.commands,
    );
    push_named_list(&mut lines, t!(VERIFY_LABEL_HOOKS).as_ref(), &report.hooks);
    push_named_list(
        &mut lines,
        t!(VERIFY_LABEL_CATALOG_READERS).as_ref(),
        &report.catalog_readers,
    );
    if let Some(provider) = &report.provider_id {
        lines.push(format!(
            "  {}",
            t!(VERIFY_PROVIDER_LINE, provider = provider.as_str())
        ));
    }
    push_named_list(
        &mut lines,
        t!(VERIFY_LABEL_CONFIG_KEYS).as_ref(),
        &report.config_keys,
    );
    push_named_list(
        &mut lines,
        t!(VERIFY_LABEL_SECRETS).as_ref(),
        &report.secrets,
    );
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
    lines.push(format!(
        "  {}",
        t!(INSPECT_SCOPE_LINE, scope = entry.scope.as_str())
    ));
    lines.push(format!(
        "  {}",
        t!(
            INSPECT_DIRECTORY_LINE,
            directory = entry.directory.display().to_string()
        )
    ));
    if let Some(record) = &entry.provenance {
        let provenance = match record.source_kind {
            InstallSourceKind::Git => match &record.git_commit {
                Some(commit) => format!("{} ({})", record.source_spec, short_hash(commit)),
                None => record.source_spec.clone(),
            },
            InstallSourceKind::Local => record.source_spec.clone(),
        };
        lines.push(format!(
            "  {}",
            t!(SOURCE_LINE, source = provenance.as_str())
        ));
    }
    if !files.is_empty() {
        lines.push(format!("  {}", t!(INSPECT_FILES_HEADING)));
        for file in files {
            lines.push(format!("    {file}"));
        }
    }
    if let Some(manifest) = manifest {
        lines.push(format!("  {}", t!(INSPECT_MANIFEST_HEADING)));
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
