use std::path::Path;

use rust_i18n::t;

use super::UpdateRunCtx;
use crate::{
    cli_ui,
    update::{
        plan::format_update_outcome,
        strings::{
            EXTENSION_REFRESH_SKIPPED, STAGE_REFRESH, STAGE_REFRESH_DONE, STAGE_REFRESH_SKIPPED,
        },
        types::{UpdateOptions, UpdateOutcome},
    },
};

pub(super) fn finish_up_to_date(
    ctx: &UpdateRunCtx<'_>,
    options: &UpdateOptions,
    home: &Path,
    outcome: &UpdateOutcome,
    user_data_dir: &Path,
    stdout_styled: bool,
) -> String {
    let status = ctx.status;
    let mut output = format_update_outcome(outcome, user_data_dir, stdout_styled);
    if options.check_only {
        return output;
    }
    let official_total = crate::ext::OFFICIAL_EXTENSIONS.len() as u64;
    status.start_items(0, 0, t!(STAGE_REFRESH).as_ref(), official_total);
    match crate::ext::reconcile_official_extensions_with_progress(
        home,
        ctx.cancel,
        &mut |current, total_count, name| {
            let detail = t!(
                crate::ext::strings::PROGRESS_OFFICIAL_ITEM,
                current = current.to_string(),
                total = total_count.to_string(),
                name = name
            )
            .to_string();
            status.set_item_progress(current as u64, total_count as u64, &detail);
        },
    ) {
        Ok(report) => {
            status.finish_ok(0, 0, t!(STAGE_REFRESH_DONE).as_ref());
            if let Some(summary) =
                crate::ext::format_official_sync_summary(&report, stdout_styled, false)
            {
                output.push('\n');
                output.push_str(&summary);
            }
        }
        Err(error) => {
            status.finish_warn(0, 0, t!(STAGE_REFRESH_SKIPPED).as_ref());
            let note = t!(EXTENSION_REFRESH_SKIPPED, error = error.to_string()).to_string();
            output.push('\n');
            output.push_str(&cli_ui::format_warn(&note, stdout_styled));
        }
    }
    if let Some(note) = ensure_sandbox_after_update(ctx, &outcome.binary_path, stdout_styled, None)
    {
        output.push('\n');
        output.push_str(&note);
    }
    output
}

pub(super) fn refresh_after_install(
    ctx: &UpdateRunCtx<'_>,
    outcome: &UpdateOutcome,
    user_data_dir: &Path,
    stdout_styled: bool,
) -> String {
    let status = ctx.status;
    let total_stages = ctx.total_stages;
    status.start_spinner(5, total_stages, t!(STAGE_REFRESH).as_ref());
    let mut output = format_update_outcome(outcome, user_data_dir, stdout_styled);
    let mut sync_command = std::process::Command::new(&outcome.binary_path);
    sync_command.args(["ext", "sync", "--official"]);
    if !stdout_styled {
        sync_command.env("NO_COLOR", "1");
    }
    match sync_command.output() {
        Ok(result) if result.status.success() => {
            status.finish_ok(5, total_stages, t!(STAGE_REFRESH_DONE).as_ref());
            let sync_stdout = String::from_utf8_lossy(&result.stdout);
            let trimmed = sync_stdout.trim();
            if !trimmed.is_empty() {
                output.push('\n');
                output.push_str(trimmed);
            }
        }
        Ok(_) | Err(_) => {
            status.finish_warn(5, total_stages, t!(STAGE_REFRESH_SKIPPED).as_ref());
            output.push('\n');
            output.push_str(&cli_ui::format_note(
                t!("update.extension_refresh_next_startup").as_ref(),
                stdout_styled,
            ));
        }
    }
    if let Some(note) = ensure_sandbox_after_update(
        ctx,
        &outcome.binary_path,
        stdout_styled,
        Some((6, total_stages)),
    ) {
        output.push('\n');
        output.push_str(&note);
    }
    output
}

#[cfg(feature = "bundled")]
fn ensure_sandbox_after_update(
    ctx: &UpdateRunCtx<'_>,
    binary_path: &Path,
    stdout_styled: bool,
    stage: Option<(usize, usize)>,
) -> Option<String> {
    if std::env::var("LH_SKIP_SANDBOX_SETUP").ok().as_deref() == Some("1") {
        return None;
    }
    let skipped = || {
        Some(cli_ui::format_warn(
            t!("cli.sandbox_setup_skipped").as_ref(),
            stdout_styled,
        ))
    };
    if ctx.cancel.is_cancelled() {
        return skipped();
    }
    if let Some((step, total)) = stage {
        ctx.status
            .announce_stage(step, total, t!("cli.sandbox_ensuring").as_ref());
    }
    let mut command = std::process::Command::new(binary_path);
    command
        .args(["sandbox", "setup"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::inherit());
    if !stdout_styled {
        command.env("NO_COLOR", "1");
    }
    match command.output() {
        Ok(result) if result.status.success() => {
            let text = String::from_utf8_lossy(&result.stdout);
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        }
        Ok(_) | Err(_) => skipped(),
    }
}

#[cfg(not(feature = "bundled"))]
fn ensure_sandbox_after_update(
    _ctx: &UpdateRunCtx<'_>,
    _binary_path: &Path,
    _stdout_styled: bool,
    _stage: Option<(usize, usize)>,
) -> Option<String> {
    None
}
