use std::{io::IsTerminal, path::PathBuf};

use lh_cli::{
    acp, app,
    cli::{CliCommand, HelpTopic, ResumeTarget, error_help_topic, format_help, parse_args},
    exec,
    ext::{run_cli_command, try_run_sync_cli_command},
    login, paths, sandbox_setup, startup, storage_cmd, terminal, update,
};
use ratatui::{Terminal, backend::CrosstermBackend};
use tokio::sync::mpsc;

fn main() {
    terminal::install_panic_hook();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = match parse_args(&args) {
        Ok(command) => command,
        Err(error) => {
            eprintln!("lh: {error}");
            let topic = error_help_topic(&args);
            eprintln!("\n{}", format_help(topic));
            std::process::exit(2);
        }
    };
    match command {
        CliCommand::Help(topic) => println!("{}", format_help(topic)),
        CliCommand::Version => println!("{}", update::version_line()),
        CliCommand::Login { provider } => {
            let code = run_login(provider.as_deref());
            std::process::exit(code);
        }
        CliCommand::Update(options) => {
            let home = paths::home();
            match update::run_update(&options, &home) {
                Ok(output) => println!("{output}"),
                Err(error) => {
                    eprintln!("lh: {error}");
                    std::process::exit(1);
                }
            }
        }
        CliCommand::Uninstall(options) => {
            let home = paths::home();
            match update::run_uninstall(&options, &home) {
                Ok(output) => println!("{output}"),
                Err(error) => {
                    eprintln!("lh: {error}");
                    std::process::exit(1);
                }
            }
        }
        CliCommand::Exec(options) => {
            let code = run_exec(options);
            std::process::exit(code);
        }
        CliCommand::Acp => {
            let code = run_acp();
            std::process::exit(code);
        }
        CliCommand::SandboxSetup { image } => {
            let home = paths::home();
            match sandbox_setup::run_sandbox_setup(image.as_deref(), &home) {
                Ok(output) => println!("{output}"),
                Err(error) => {
                    eprintln!("lh: {error}");
                    std::process::exit(1);
                }
            }
        }
        CliCommand::StorageStatus { all_projects } => {
            let cwd = match std::env::current_dir() {
                Ok(dir) => dir,
                Err(error) => {
                    eprintln!("lh: {error}");
                    std::process::exit(1);
                }
            };
            let home = paths::home();
            match storage_cmd::run_storage_status(&cwd, &home, all_projects) {
                Ok(output) => println!("{output}"),
                Err(error) => {
                    eprintln!("lh: {error}");
                    std::process::exit(1);
                }
            }
        }
        CliCommand::StoragePrune {
            caches,
            all_projects,
            dry_run,
        } => {
            if let Err(error) = run_storage_prune(caches, all_projects, dry_run) {
                eprintln!("lh: {error}");
                std::process::exit(1);
            }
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
        | CliCommand::ExtInspect { .. } => {
            if let Err(error) = run_ext(command) {
                eprintln!("lh: {error}");
                std::process::exit(1);
            }
        }
        CliCommand::Tui {
            explicit_extensions,
            resume,
            alt_screen,
            initial_prompt,
        } => {
            if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
                let topic = if resume.is_some() {
                    HelpTopic::Resume
                } else {
                    HelpTopic::Main
                };
                eprintln!("{}", lh_cli::ui::tr("cli.tui_requires_terminal"));
                eprintln!("{}", format_help(topic));
                std::process::exit(2);
            }
            if let Err(error) = run_tui(explicit_extensions, resume, alt_screen, initial_prompt) {
                eprintln!("lh: {error}");
                std::process::exit(1);
            }
        }
    }
}

fn run_storage_prune(caches: bool, all_projects: bool, dry_run: bool) -> Result<(), String> {
    let cwd = std::env::current_dir().map_err(|error| error.to_string())?;
    let home = paths::home();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    let output = runtime.block_on(storage_cmd::run_storage_prune(
        &cwd,
        &home,
        storage_cmd::StoragePruneRequest {
            caches,
            all_projects,
            dry_run,
        },
    ))?;
    println!("{output}");
    Ok(())
}

fn run_ext(command: CliCommand) -> Result<(), String> {
    let cwd = std::env::current_dir().map_err(|error| error.to_string())?;
    let home = paths::home();
    if let Some(sync_result) = try_run_sync_cli_command(&command, &cwd, &home) {
        let output = sync_result?;
        if !output.is_empty() {
            println!("{output}");
        }
        return Ok(());
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    let output = runtime.block_on(run_cli_command(command, &cwd, &home))?;
    if !output.is_empty() {
        println!("{output}");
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
            eprintln!("lh: {error}");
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
            eprintln!("lh: {error}");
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
            eprintln!("lh: {error}");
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
        let (state, handles) = Box::pin(startup::initialize(
            engine_tx,
            explicit_extensions,
            alt_screen,
        ))
        .await?;

        let mut raw = terminal::RawMode::enter(alt_screen).map_err(|error| error.to_string())?;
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
        terminal.show_cursor().map_err(|error| error.to_string())?;
        result
    })
}

fn spawn_input_reader(input_tx: mpsc::UnboundedSender<terminal::Input>) {
    std::thread::spawn(move || {
        while let Ok(event) = crossterm::event::read() {
            if let Some(input) = terminal::decode(event)
                && input_tx.send(input).is_err()
            {
                break;
            }
        }
    });
}
