use std::collections::HashMap;

use lh_core::api::extensions::{InstallScope, InstallSourceKind, ListedExtension};
use rust_i18n::t;

use super::{ExtensionListStatus, extension_source_label, short_hash, stdout_styled};
use crate::{
    cli_ui,
    ext::strings::{
        BADGE_INVALID_MANIFEST, BADGE_NEEDS_CONFIG, BADGE_NOT_UPDATED, BADGE_OFF, BADGE_ON,
        BADGE_OVERRIDE, BADGE_SHADOWED, BADGE_TRUSTED, BADGE_UNTRUSTED, GLOBAL_HEADING,
        LIST_EMPTY_HINT, NONE, PATH_LINE, PROJECT_HEADING, SOURCE_LINE,
    },
};

pub(crate) fn format_listed_with_status(
    extensions: &[ListedExtension],
    statuses: &HashMap<String, ExtensionListStatus>,
) -> String {
    format_listed_with_style(extensions, statuses, stdout_styled())
}

fn format_listed_with_style(
    extensions: &[ListedExtension],
    statuses: &HashMap<String, ExtensionListStatus>,
    styled: bool,
) -> String {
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
        push_group(&mut lines, &t!(GLOBAL_HEADING), &user, statuses, styled);
    }
    if !project.is_empty() {
        if !lines.is_empty() {
            lines.push(String::new());
        }
        push_group(&mut lines, &t!(PROJECT_HEADING), &project, statuses, styled);
    }
    lines.join("\n")
}

fn push_group(
    lines: &mut Vec<String>,
    heading: &str,
    entries: &[&ListedExtension],
    statuses: &HashMap<String, ExtensionListStatus>,
    styled: bool,
) {
    lines.push(cli_ui::format_heading(heading, styled));
    let max_label_width = entries
        .iter()
        .map(|entry| entry_label_width(entry))
        .max()
        .unwrap_or(0);
    for entry in entries {
        push_entry(
            lines,
            entry,
            statuses.get(&entry.name),
            max_label_width,
            styled,
        );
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
    status: Option<&ExtensionListStatus>,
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
    let badges = collect_badges(entry, status, styled);
    if !badges.is_empty() {
        let pad = max_label_width.saturating_sub(entry_label_width(entry)) + 2;
        header.push_str(&" ".repeat(pad));
        header.push_str(&badges.join(" "));
    }
    lines.push(header);
    if let Some(origin) = origin_line(entry) {
        lines.push(format!("    {}", cli_ui::format_muted(&origin, styled)));
    }
}

fn origin_line(entry: &ListedExtension) -> Option<String> {
    let comes_with_lh = entry.scope == InstallScope::User
        && !entry.is_override
        && crate::ext::is_official_extension(&entry.name);
    match &entry.provenance {
        Some(record) => {
            let provenance = match record.source_kind {
                InstallSourceKind::Git => match &record.git_commit {
                    Some(commit) => format!("{} ({})", record.source_spec, short_hash(commit)),
                    None => record.source_spec.clone(),
                },
                InstallSourceKind::Local => record.source_spec.clone(),
            };
            Some(t!(SOURCE_LINE, source = provenance.as_str()).to_string())
        }
        None if comes_with_lh => None,
        None => Some(t!(PATH_LINE, path = entry.directory.display().to_string()).to_string()),
    }
}

pub(super) fn collect_badges(
    entry: &ListedExtension,
    status: Option<&ExtensionListStatus>,
    styled: bool,
) -> Vec<String> {
    let mut badges = Vec::new();
    if let Some(status) = status {
        push_status_badges(status, styled, &mut badges);
        let source = extension_source_label(&entry.name, entry.scope, entry.read_only);
        badges.push(cli_ui::format_muted(&source, styled));
        if status.left_out_of_updates {
            badges.push(cli_ui::format_tone(
                "33",
                t!(BADGE_NOT_UPDATED).as_ref(),
                styled,
            ));
        }
    }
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

fn push_status_badges(status: &ExtensionListStatus, styled: bool, badges: &mut Vec<String>) {
    if status.needs_config && !status.enabled {
        badges.push(cli_ui::format_tone(
            "33",
            t!(BADGE_NEEDS_CONFIG).as_ref(),
            styled,
        ));
    } else if status.enabled {
        badges.push(cli_ui::format_tone("32", t!(BADGE_ON).as_ref(), styled));
        if status.needs_config {
            badges.push(cli_ui::format_tone(
                "33",
                t!(BADGE_NEEDS_CONFIG).as_ref(),
                styled,
            ));
        }
    } else {
        badges.push(cli_ui::format_tone("90", t!(BADGE_OFF).as_ref(), styled));
    }
}
