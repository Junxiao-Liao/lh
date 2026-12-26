mod config_summary;
mod details;
mod listing;

use std::{io::IsTerminal, path::PathBuf};

use lh_core::api::config::WriteScope;
use lh_core::api::extensions::{
    CopyResult, InstallError, InstallScope, InstallSourceKind, InstalledExtension, SyncEntry,
};
use rust_i18n::t;

pub(crate) use self::{
    config_summary::{
        ConfigFieldDisplay, ConfigSummaryDisplay, SecretFieldDisplay, format_config_summary,
    },
    details::{format_inspected, format_verified},
    listing::format_listed_with_status,
};
use crate::{
    cli_ui,
    ext::strings::{
        BADGE_SOURCE_GLOBAL, BADGE_SOURCE_OFFICIAL, BADGE_SOURCE_PROJECT, BADGE_SOURCE_PROJECT_RO,
        CONFIG_UPDATED, CONFIG_WARNING_ISSUES, COPIED_FORK, COPIED_OVERRIDE, CREATED, DIFF_EMPTY,
        DISABLED, ENABLED, INSTALLED, LINKS_LEFT_OUT, REMOVED, REVERTED, SYNC_EMPTY, SYNC_FAILED,
        SYNC_OVERRIDE_KEPT, SYNC_STATUS_CURRENT, SYNC_STATUS_UPDATED, SYNC_SUMMARY,
    },
};

#[derive(Clone, Debug)]
pub(super) struct ExtensionListStatus {
    pub enabled: bool,
    pub needs_config: bool,
    pub left_out_of_updates: bool,
}

pub(crate) fn extension_source_label(name: &str, scope: InstallScope, read_only: bool) -> String {
    let label = match scope {
        InstallScope::Project if read_only => BADGE_SOURCE_PROJECT_RO,
        InstallScope::Project => BADGE_SOURCE_PROJECT,
        InstallScope::User if crate::ext::is_official_extension(name) => BADGE_SOURCE_OFFICIAL,
        InstallScope::User => BADGE_SOURCE_GLOBAL,
    };
    t!(label).to_string()
}

pub(super) fn stdout_styled() -> bool {
    cli_ui::colors_enabled(std::io::stdout().is_terminal())
}

pub(crate) fn left_out_links_text(links: &[PathBuf]) -> Option<String> {
    (!links.is_empty()).then(|| {
        let names: Vec<_> = links
            .iter()
            .map(|link| link.display().to_string())
            .collect();
        t!(LINKS_LEFT_OUT, links = names.join(", ")).to_string()
    })
}

fn with_left_out_links(text: String, links: &[PathBuf], styled: bool) -> String {
    left_out_links_text(links)
        .into_iter()
        .fold(text, |text, left_out| {
            format!("{text}\n  {}", cli_ui::format_warn(&left_out, styled))
        })
}

pub fn format_installed(installed: &InstalledExtension) -> String {
    let record = &installed.record;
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
    let styled = stdout_styled();
    with_left_out_links(
        cli_ui::format_ok(&text, styled),
        &installed.left_out_links,
        styled,
    )
}

pub(super) fn format_created(
    plan: &lh_core::api::extensions::ScaffoldPlan,
    scope: InstallScope,
) -> String {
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
    let styled = stdout_styled();
    with_left_out_links(
        cli_ui::format_ok(&text, styled),
        &result.left_out_links,
        styled,
    )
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
            with_left_out_links(line, &entry.left_out_links, styled)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn format_sync_failure(name: &str, scope: InstallScope, error: &InstallError) -> String {
    t!(
        SYNC_FAILED,
        name = name,
        scope = scope.as_str(),
        error = error.to_string()
    )
    .to_string()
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

pub(super) fn format_enabled(name: &str, scope: WriteScope) -> String {
    let text = t!(ENABLED, name = name, scope = scope.as_str()).to_string();
    cli_ui::format_ok(&text, stdout_styled())
}

pub(super) fn format_disabled(name: &str, scope: WriteScope) -> String {
    let text = t!(DISABLED, name = name, scope = scope.as_str()).to_string();
    cli_ui::format_ok(&text, stdout_styled())
}

pub(super) fn format_config_updated(
    name: &str,
    scope: WriteScope,
    warning: Option<&str>,
) -> String {
    let styled = stdout_styled();
    let base = t!(CONFIG_UPDATED, name = name, scope = scope.as_str()).to_string();
    let mut text = cli_ui::format_ok(&base, styled);
    if let Some(issues) = warning {
        let warn_text = t!(CONFIG_WARNING_ISSUES, name = name, issues = issues).to_string();
        text.push('\n');
        text.push_str(&cli_ui::format_warn(&warn_text, styled));
    }
    text
}

pub(super) fn short_hash(hash: &str) -> &str {
    let len = hash.len().min(12);
    &hash[..len]
}
