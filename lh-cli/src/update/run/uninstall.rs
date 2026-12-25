use std::{
    fs,
    io::{IsTerminal, Write},
    path::{Path, PathBuf},
};

use lh_core::api::project_state::{UserStateRoots, user_state_roots};
use rust_i18n::t;
use tokio_util::sync::CancellationToken;

use crate::{
    cli_ui,
    interrupt::cancel_on_interrupt,
    update::{
        plan::{format_uninstall_outcome, format_uninstall_plan},
        replace::{
            directory_size_bytes, directory_stats, remove_directories_with_progress,
            remove_executable, resolve_target_executable,
        },
        strings::{
            UNINSTALL_ITEM_PROGRESS, UNINSTALL_STAGE_BINARY, UNINSTALL_STAGE_BINARY_DONE,
            UNINSTALL_STAGE_CACHE, UNINSTALL_STAGE_CACHE_ABSENT, UNINSTALL_STAGE_CACHE_DONE,
            UNINSTALL_STAGE_DATA, UNINSTALL_STAGE_DATA_ABSENT, UNINSTALL_STAGE_DATA_DONE,
            UNINSTALL_STAGE_FINALIZE_DONE,
        },
        types::{UninstallOptions, UninstallOutcome, UpdateError},
    },
};

pub fn run_uninstall(options: &UninstallOptions, home: &Path) -> Result<String, UpdateError> {
    let binary_path = resolve_target_executable()?;
    let roots = user_state_roots(home);
    let user_data_dir = roots.data_dir().to_path_buf();
    let interactive = std::io::stdin().is_terminal() && std::io::stderr().is_terminal();
    let stderr_styled = cli_ui::colors_enabled(std::io::stderr().is_terminal());
    let user_data_bytes = user_data_dir
        .exists()
        .then(|| directory_size_bytes(&user_data_dir));

    if !options.yes && interactive {
        let _ = writeln!(
            std::io::stderr().lock(),
            "{}",
            format_uninstall_plan(&binary_path, &user_data_dir, user_data_bytes, stderr_styled)
        );
        if !prompt_yes_no(
            t!(
                "update.uninstall_prompt_binary",
                path = binary_path.display().to_string()
            )
            .as_ref(),
        ) {
            return Ok(t!("update.uninstall_cancelled").to_string());
        }
    }
    let purge = if options.remove_data {
        true
    } else if !options.yes && interactive {
        match user_data_bytes {
            Some(bytes) => prompt_yes_no(
                t!(
                    "update.uninstall_prompt_data",
                    path = user_data_dir.display().to_string(),
                    size = cli_ui::format_bytes(bytes)
                )
                .as_ref(),
            ),
            None => false,
        }
    } else {
        false
    };

    remove_installation(binary_path, &roots, purge)
}

struct InterruptCheck<'a> {
    cancel: CancellationToken,
    directories: Vec<&'a Path>,
}

impl InterruptCheck<'_> {
    fn run(&self) -> Result<(), UpdateError> {
        if !self.cancel.is_cancelled() {
            return Ok(());
        }
        let remaining: Vec<PathBuf> = self
            .directories
            .iter()
            .filter(|path| fs::symlink_metadata(path).is_ok())
            .map(|path| path.to_path_buf())
            .collect();
        if remaining.is_empty() {
            return Ok(());
        }
        Err(UpdateError::UninstallInterrupted { remaining })
    }
}

fn remove_installation(
    binary_path: PathBuf,
    roots: &UserStateRoots,
    purge: bool,
) -> Result<String, UpdateError> {
    let data_directories = [roots.data_dir(), roots.config_dir(), roots.state_dir()];
    let interrupt = InterruptCheck {
        cancel: cancel_on_interrupt(),
        directories: std::iter::once(roots.cache_dir())
            .chain(data_directories.into_iter().filter(|_| purge))
            .collect(),
    };
    let stdout_styled = cli_ui::colors_enabled(std::io::stdout().is_terminal());
    let status = cli_ui::CliStatusBar::stderr();
    let total_stages = if purge { 4 } else { 3 };

    status.start_spinner(1, total_stages, t!(UNINSTALL_STAGE_BINARY).as_ref());
    if let Err(error) = remove_executable(&binary_path) {
        status.finish_err(1, total_stages, t!(UNINSTALL_STAGE_BINARY).as_ref());
        return Err(error);
    }
    status.finish_ok(1, total_stages, t!(UNINSTALL_STAGE_BINARY_DONE).as_ref());

    let removed_cache = remove_dirs_stage(
        &status,
        &interrupt,
        &DirStageSpec {
            step: 2,
            total_stages,
            paths: &[roots.cache_dir()],
            active_label: t!(UNINSTALL_STAGE_CACHE).as_ref(),
            done_label: t!(UNINSTALL_STAGE_CACHE_DONE).as_ref(),
            absent_label: t!(UNINSTALL_STAGE_CACHE_ABSENT).as_ref(),
        },
    )?;

    let removed_user_data = if purge {
        remove_dirs_stage(
            &status,
            &interrupt,
            &DirStageSpec {
                step: 3,
                total_stages,
                paths: &data_directories,
                active_label: t!(UNINSTALL_STAGE_DATA).as_ref(),
                done_label: t!(UNINSTALL_STAGE_DATA_DONE).as_ref(),
                absent_label: t!(UNINSTALL_STAGE_DATA_ABSENT).as_ref(),
            },
        )?
    } else {
        false
    };

    status.finish_ok(
        total_stages,
        total_stages,
        t!(UNINSTALL_STAGE_FINALIZE_DONE).as_ref(),
    );

    let outcome = UninstallOutcome {
        removed_binary: binary_path,
        user_data_directory: roots.data_dir().to_path_buf(),
        config_directory: roots.config_dir().to_path_buf(),
        cache_directory: roots.cache_dir().to_path_buf(),
        state_directory: roots.state_dir().to_path_buf(),
        removed_user_data,
        removed_cache,
    };
    Ok(format_uninstall_outcome(&outcome, stdout_styled))
}

struct DirStageSpec<'a> {
    step: usize,
    total_stages: usize,
    paths: &'a [&'a Path],
    active_label: &'a str,
    done_label: &'a str,
    absent_label: &'a str,
}

fn remove_dirs_stage(
    status: &cli_ui::CliStatusBar,
    interrupt: &InterruptCheck<'_>,
    spec: &DirStageSpec<'_>,
) -> Result<bool, UpdateError> {
    interrupt.run()?;
    if !spec
        .paths
        .iter()
        .any(|path| fs::symlink_metadata(path).is_ok())
    {
        status.finish_ok(spec.step, spec.total_stages, spec.absent_label);
        return Ok(false);
    }
    let stats = directory_stats(spec.paths);
    status.start_items(spec.step, spec.total_stages, spec.active_label, stats.files);
    let result = remove_directories_with_progress(spec.paths, &mut |removed| {
        let detail = t!(
            UNINSTALL_ITEM_PROGRESS,
            current = removed.files.to_string(),
            total = stats.files.to_string(),
            size = cli_ui::format_bytes(removed.bytes)
        )
        .to_string();
        status.set_item_progress(removed.files, stats.files, &detail);
        interrupt.run()
    });
    match result {
        Ok(removed_any) => {
            status.finish_ok(spec.step, spec.total_stages, spec.done_label);
            Ok(removed_any)
        }
        Err(error @ UpdateError::UninstallInterrupted { .. }) => Err(error),
        Err(error) => {
            status.finish_err(spec.step, spec.total_stages, spec.active_label);
            Err(error)
        }
    }
}

fn prompt_yes_no(prompt: &str) -> bool {
    let mut stderr = std::io::stderr().lock();
    let _ = write!(stderr, "{prompt}");
    let _ = stderr.flush();
    drop(stderr);
    let mut response = String::new();
    if std::io::stdin().read_line(&mut response).is_ok() {
        matches!(response.trim().to_ascii_lowercase().as_str(), "y" | "yes")
    } else {
        false
    }
}
