use std::{
    io::{self, IsTerminal, Write},
    path::PathBuf,
    time::Instant,
};

use lh_cli::{
    acp, app,
    cli::{CliCommand, ResumeTarget, format_help, format_usage_error, parse_args},
    command_failure::CommandFailure,
    cpu_profile::describe_saved,
    exec,
    ext::{run_cli_command, try_run_sync_cli_command},
    login, paths, sandbox_setup, startup, storage_cmd, terminal, update,
};
use lh_core::api::cpu_profile::finish_cpu_profile;
use lh_core::api::diagnostics::{RecordedProgram, start_log_recording};
use ratatui::{Terminal, backend::CrosstermBackend};
use tokio::sync::mpsc;

#[cfg(target_env = "musl")]
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn write_stdout(text: &str) {
    let _ = writeln!(io::stdout().lock(), "{text}");
}

fn write_stderr(text: &str) {
    let _ = writeln!(io::stderr().lock(), "{text}");
}

fn report_failure(failure: &CommandFailure) -> i32 {
    if let CommandFailure::PartlyFailed {
        done: Some(done), ..
    } = failure
    {
        write_stdout(done);
    }
    write_stderr(&format!("lh: {failure}"));
    failure.exit_code()
}

fn finish_text_command(result: Result<String, impl Into<CommandFailure>>) -> i32 {
    match result {
        Ok(output) => {
            write_stdout(&output);
            0
        }
        Err(error) => report_failure(&error.into()),
    }
}

fn main() {
    let started = Instant::now();
    terminal::install_panic_hook();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = match parse_args(&args) {
        Ok(command) => command,
        Err(error) => {
            write_stderr(&format_usage_error(&error, &args));
            std::process::exit(2);
        }
    };
    let code = match prepare_user_state(&command) {
        Ok(()) => dispatch_recorded_command(command, started),
        Err(error) => {
            write_stderr(&format!("lh: {error}"));
            1
        }
    };
    if code != 0 {
        std::process::exit(code);
    }
}

fn prepare_user_state(command: &CliCommand) -> Result<(), String> {
    if matches!(command, CliCommand::Help(_) | CliCommand::Version) {
        return Ok(());
    }
    move_old_user_state(command)?;
    for error in lh_core::api::project_state::delete_saved_project_memory(&paths::home()) {
        write_stderr(&format!("lh: {error}"));
    }
    Ok(())
}

fn move_old_user_state(command: &CliCommand) -> Result<(), String> {
    let moved = lh_core::api::project_state::migrate_user_state_if_needed(&paths::home())
        .map_err(|error| error.to_string());
    match (command, moved) {
        (CliCommand::Update(_) | CliCommand::Uninstall(_), Err(error)) => {
            write_stderr(&format!("lh: {error}"));
            Ok(())
        }
        (_, moved) => moved,
    }
}

fn dispatch_recorded_command(command: CliCommand, started: Instant) -> i32 {
    let has_sessions = matches!(
        command,
        CliCommand::Exec(_) | CliCommand::Acp | CliCommand::Tui { .. }
    );
    let recording = has_sessions
        .then(|| {
            start_log_recording(
                RecordedProgram {
                    program: env!("CARGO_BIN_NAME"),
                    version: env!("CARGO_PKG_VERSION"),
                    started,
                },
                &paths::home(),
            )
        })
        .flatten();
    let code = dispatch_command(command);
    if has_sessions {
        report_unfinished_cpu_profile();
    }
    if let Some(recording) = recording {
        recording.finish();
    }
    code
}

fn report_unfinished_cpu_profile() {
    match finish_cpu_profile() {
        Some(Ok(profile)) => {
            let path = profile.database.display().to_string();
            write_stderr(&format!("lh: {}", describe_saved(&profile, &path)));
        }
        Some(Err(error)) => write_stderr(&format!("lh: {error}")),
        None => {}
    }
}

fn dispatch_command(command: CliCommand) -> i32 {
    match command {
        CliCommand::Help(topic) => {
            write_stdout(&format_help(topic));
            0
        }
        CliCommand::Version => {
            write_stdout(&update::version_line());
            0
        }
        CliCommand::Login { provider } => run_login(provider.as_deref()),
        CliCommand::Update(options) => {
            let home = paths::home();
            finish_text_command(update::run_update(&options, &home))
        }
        CliCommand::Uninstall(options) => {
            let home = paths::home();
            finish_text_command(update::run_uninstall(&options, &home))
        }
        CliCommand::Exec(options) => run_exec(options),
        CliCommand::Acp => run_acp(),
        CliCommand::SandboxSetup { image } => {
            let home = paths::home();
            finish_text_command(sandbox_setup::run_sandbox_setup(image.as_deref(), &home))
        }
        CliCommand::StorageStatus { all_projects } => {
            finish_text_command(run_storage_status(all_projects))
        }
        CliCommand::StoragePrune {
            caches,
            deep_research,
            all_projects,
            dry_run,
        } => finish_text_command(run_storage_prune(storage_cmd::StoragePruneRequest {
            caches,
            deep_research,
            all_projects,
            dry_run,
        })),
        CliCommand::StorageReports { run_id } => {
            finish_text_command(run_storage_reports(run_id.as_deref()))
        }
        CliCommand::Install { .. }
        | CliCommand::List
        | CliCommand::Remove { .. }
        | CliCommand::ExtList
        | CliCommand::ExtEnable { .. }
        | CliCommand::ExtDisable { .. }
        | CliCommand::ExtConfig { .. }
        | CliCommand::ExtMcp(_)
        | CliCommand::ExtNew { .. }
        | CliCommand::ExtCopy { .. }
        | CliCommand::ExtSync { .. }
        | CliCommand::ExtDiff { .. }
        | CliCommand::ExtRevert { .. }
        | CliCommand::ExtVerify { .. }
        | CliCommand::ExtInspect { .. } => match run_ext(command) {
            Ok(()) => 0,
            Err(failure) => report_failure(&failure),
        },
        CliCommand::Tui {
            explicit_extensions,
            resume,
            alt_screen,
            initial_prompt,
        } => launch_tui(explicit_extensions, resume, alt_screen, initial_prompt),
    }
}

fn launch_tui(
    explicit_extensions: Vec<PathBuf>,
    resume: Option<ResumeTarget>,
    alt_screen: bool,
    initial_prompt: Option<String>,
) -> i32 {
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        write_stderr(&lh_cli::ui::tr("cli.tui_requires_terminal"));
        return 2;
    }
    match run_tui(explicit_extensions, resume, alt_screen, initial_prompt) {
        Ok(()) => 0,
        Err(error) => {
            write_stderr(&format!("lh: {error}"));
            1
        }
    }
}

fn run_storage_status(all_projects: bool) -> Result<String, String> {
    let cwd = std::env::current_dir().map_err(|error| error.to_string())?;
    let home = paths::home();
    current_thread_runtime()?.block_on(storage_cmd::run_storage_status(&cwd, &home, all_projects))
}

fn run_storage_prune(request: storage_cmd::StoragePruneRequest) -> Result<String, String> {
    let cwd = std::env::current_dir().map_err(|error| error.to_string())?;
    let home = paths::home();
    current_thread_runtime()?.block_on(storage_cmd::run_storage_prune(&cwd, &home, request))
}

fn run_storage_reports(run_id: Option<&str>) -> Result<String, String> {
    let cwd = std::env::current_dir().map_err(|error| error.to_string())?;
    let home = paths::home();
    current_thread_runtime()?.block_on(storage_cmd::run_storage_reports(&cwd, &home, run_id))
}

fn current_thread_runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())
}

fn run_ext(command: CliCommand) -> Result<(), CommandFailure> {
    let cwd = std::env::current_dir().map_err(|error| error.to_string())?;
    let home = paths::home();
    if let Some(sync_result) = try_run_sync_cli_command(&command, &cwd, &home) {
        let output = sync_result?;
        if !output.is_empty() {
            write_stdout(&output);
        }
        return Ok(());
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    let output = runtime.block_on(run_cli_command(command, &cwd, &home))?;
    if !output.is_empty() {
        write_stdout(&output);
    }
    Ok(())
}

fn run_login(provider: Option<&str>) -> i32 {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            write_stderr(&format!("lh: {error}"));
            return 1;
        }
    };
    runtime.block_on(login::run_cli_login(provider))
}

fn run_exec(options: exec::ExecOptions) -> i32 {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            write_stderr(&format!("lh: {error}"));
            return exec::exit_code::FAILURE;
        }
    };
    runtime.block_on(exec::run(options))
}

fn run_acp() -> i32 {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            write_stderr(&format!("lh: {error}"));
            return 1;
        }
    };
    runtime.block_on(acp::run())
}

fn run_tui(
    explicit_extensions: Vec<PathBuf>,
    resume: Option<ResumeTarget>,
    alt_screen: bool,
    initial_prompt: Option<String>,
) -> Result<(), String> {
    lh_core::api::tools::verify_platform_shell().map_err(|error| error.to_string())?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    runtime.block_on(async {
        let (input_tx, input_rx) = mpsc::unbounded_channel();
        let (engine_tx, engine_rx) = mpsc::unbounded_channel();
        let (state, handles) =
            Box::pin(startup::initialize(engine_tx, explicit_extensions)).await?;
        if let Some(ResumeTarget::Session(id)) = &resume {
            handles.find_session(id)?;
        }

        let mut raw = terminal::RawMode::enter(alt_screen).map_err(|error| error.to_string())?;
        terminal::keep_text_attributes();
        let backend = CrosstermBackend::new(raw.stdout());
        let mut terminal = Terminal::new(backend).map_err(|error| error.to_string())?;
        spawn_input_reader(input_tx);

        let result = Box::pin(app::run::run(
            &mut terminal,
            state,
            handles,
            input_rx,
            engine_rx,
            app::run::RunOptions {
                resume,
                initial_prompt,
            },
        ))
        .await;
        let _ = terminal.show_cursor();
        result
    })
}

fn spawn_input_reader(input_tx: mpsc::UnboundedSender<terminal::Input>) {
    std::thread::spawn(move || {
        let _ = terminal::read_inputs(|input| input_tx.send(input).is_ok());
    });
}
