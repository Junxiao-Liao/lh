use lh_core::api::extensions::{InstallSourceKind, ListedExtension, VerifyReport};
use rust_i18n::t;

use super::{listing::collect_badges, short_hash, stdout_styled};
use crate::{
    cli_ui,
    ext::strings::{
        INSPECT_DIRECTORY_LINE, INSPECT_FILES_HEADING, INSPECT_MANIFEST_HEADING,
        INSPECT_SCOPE_LINE, SOURCE_LINE, VERIFIED_HEADER, VERIFY_LABEL_CATALOG_READERS,
        VERIFY_LABEL_COMMANDS, VERIFY_LABEL_CONFIG_KEYS, VERIFY_LABEL_HOOKS, VERIFY_LABEL_KINDS,
        VERIFY_LABEL_PRIMITIVES, VERIFY_LABEL_SECRETS, VERIFY_LABEL_TOOLS, VERIFY_PROVIDER_LINE,
    },
};

pub(crate) fn format_verified(report: &VerifyReport) -> String {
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

pub(crate) fn format_inspected(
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
    let badges = collect_badges(entry, None, styled);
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
