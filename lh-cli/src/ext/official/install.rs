use std::{fs, io::IsTerminal, path::Path};

use lh_core::api::extensions::InstallScope;
use rust_i18n::t;
use tokio_util::sync::CancellationToken;

use super::{
    hash::{SHIPPED_FILES, official_content_hash, shipped_files},
    state::{read_official_state, set_record, write_official_state},
};
use crate::{
    cli_ui,
    command_failure::CommandFailure,
    ext::{
        official_catalog::{OFFICIAL_EXTENSIONS, OfficialExtension},
        strings::{
            ERROR_NO_PARENT, OFFICIAL_INSTALL_INTERRUPTED, OFFICIAL_INSTALLED_ONE,
            OFFICIAL_UNKNOWN, PROGRESS_INSTALLING_OFFICIAL, PROGRESS_INSTALLING_OFFICIAL_ONE,
            PROGRESS_OFFICIAL_ITEM,
        },
    },
};

pub fn install_official(
    workspace_root: &Path,
    home: &Path,
    scope: InstallScope,
    name: Option<&str>,
    cancel: &CancellationToken,
) -> Result<String, CommandFailure> {
    let target_root = match scope {
        InstallScope::User => lh_core::api::project_state::user_extensions_directory(home),
        InstallScope::Project => {
            lh_core::api::project_state::project_extensions_directory(workspace_root)
        }
    };
    fs::create_dir_all(&target_root).map_err(|error| error.to_string())?;
    let mut selected: Vec<&OfficialExtension> = match name {
        None => OFFICIAL_EXTENSIONS.iter().collect(),
        Some(wanted) => {
            let Some(found) = OFFICIAL_EXTENSIONS.iter().find(|ext| ext.name == wanted) else {
                let available: Vec<&str> = OFFICIAL_EXTENSIONS.iter().map(|ext| ext.name).collect();
                return Err(t!(
                    OFFICIAL_UNKNOWN,
                    name = wanted,
                    available = available.join(", ").as_str()
                )
                .to_string()
                .into());
            };
            vec![found]
        }
    };
    let styled = cli_ui::colors_enabled(std::io::stdout().is_terminal());
    let status = cli_ui::CliStatusBar::stderr();
    let total = selected.len();
    let single_name = (total == 1)
        .then(|| selected.first().map(|ext| ext.name))
        .flatten();
    if let Some(ext_name) = single_name {
        let label = t!(PROGRESS_INSTALLING_OFFICIAL_ONE, name = ext_name).to_string();
        status.start_spinner(1, 1, &label);
    } else {
        status.start_items(
            1,
            1,
            t!(PROGRESS_INSTALLING_OFFICIAL).as_ref(),
            total as u64,
        );
    }
    let lines = install_selected_extensions(&selected, &target_root, styled, &status, cancel)?;
    let is_complete = lines.len() == total;
    if scope == InstallScope::User {
        selected.truncate(lines.len());
        record_user_install_state(home, &selected, is_complete && name.is_none())?;
    }
    if !is_complete {
        return Err(CommandFailure::Interrupted(
            t!(OFFICIAL_INSTALL_INTERRUPTED).to_string(),
        ));
    }
    Ok(lines.join("\n"))
}

fn install_selected_extensions(
    selected: &[&OfficialExtension],
    target_root: &Path,
    styled: bool,
    status: &cli_ui::CliStatusBar,
    cancel: &CancellationToken,
) -> Result<Vec<String>, String> {
    let total = selected.len();
    let mut lines = Vec::new();
    for (index, extension) in selected.iter().enumerate() {
        if cancel.is_cancelled() {
            break;
        }
        if total > 1 {
            let detail = t!(
                PROGRESS_OFFICIAL_ITEM,
                current = (index + 1).to_string(),
                total = total.to_string(),
                name = extension.name
            )
            .to_string();
            status.set_item_progress((index + 1) as u64, total as u64, &detail);
        }
        let dir = target_root.join(extension.name);
        replace_extension_directory(&dir, extension)?;
        let line = t!(
            OFFICIAL_INSTALLED_ONE,
            name = extension.name,
            path = dir.display().to_string()
        )
        .to_string();
        lines.push(cli_ui::format_ok(&line, styled));
    }
    Ok(lines)
}

fn record_user_install_state(
    home: &Path,
    selected: &[&OfficialExtension],
    mark_all_synced: bool,
) -> Result<(), String> {
    let roots = lh_core::api::project_state::user_state_roots(home);
    let global_dir = roots.global_dir();
    let sentinel = roots.official_extensions_state_file();
    let (mut state, _, _) = read_official_state(&sentinel);
    let version = crate::update::current_version().to_owned();
    let mut dirty = true;
    for extension in selected {
        set_record(
            &mut state,
            extension.name,
            &version,
            Some(official_content_hash(extension)),
            &mut dirty,
        );
    }
    if mark_all_synced {
        state.synced_version = Some(version);
    }
    write_official_state(&global_dir, &sentinel, &state)
}

fn remove_path_any(path: &Path) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if meta.is_dir() {
        let _ = fs::remove_dir_all(path);
    } else {
        let _ = fs::remove_file(path);
    }
}

pub(super) fn replace_extension_directory(
    target: &Path,
    extension: &OfficialExtension,
) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| t!(ERROR_NO_PARENT, path = target.display().to_string()).to_string())?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let pid = std::process::id();
    let staging = parent.join(format!(".staging-official-{}-{pid}", extension.name));
    let backup = parent.join(format!(".backup-official-{}-{pid}", extension.name));
    remove_path_any(&staging);
    remove_path_any(&backup);

    let write_result = (|| -> Result<(), String> {
        fs::create_dir_all(&staging).map_err(|error| error.to_string())?;
        shipped_files(extension).try_for_each(|(name, content)| {
            lh_core::api::project_state::write_atomic(&staging.join(name), content)
                .map_err(|error| error.to_string())
        })
    })();
    if let Err(error) = write_result {
        remove_path_any(&staging);
        return Err(error);
    }

    let had_target = fs::symlink_metadata(target).is_ok();
    if had_target && let Err(error) = fs::rename(target, &backup) {
        remove_path_any(&staging);
        return Err(error.to_string());
    }
    if let Err(error) = fs::rename(&staging, target) {
        remove_path_any(&staging);
        if had_target {
            let _ = fs::rename(&backup, target);
        }
        return Err(error.to_string());
    }
    if had_target {
        move_files_of_the_user(&backup, target).map_err(|error| error.to_string())?;
        remove_path_any(&backup);
    }
    Ok(())
}

fn move_files_of_the_user(previous: &Path, target: &Path) -> std::io::Result<()> {
    if !fs::symlink_metadata(previous)?.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(previous)? {
        let entry = entry?;
        if SHIPPED_FILES.iter().all(|name| entry.file_name() != *name) {
            fs::rename(entry.path(), target.join(entry.file_name()))?;
        }
    }
    Ok(())
}
