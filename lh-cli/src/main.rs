use std::{io::IsTerminal, path::PathBuf};

use lh_cli::{
    acp, app, exec,
    ext::{CliCommand, HelpTopic, format_help, parse_args, run_cli_command},
    paths, startup, terminal, update,
};
use ratatui::{Terminal, backend::CrosstermBackend};
use tokio::sync::mpsc;

rust_i18n::i18n!("locales");

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = match parse_args(&args) {
        Ok(command) => command,
        Err(error) => {
            eprintln!("{error}");
            let topic = error_help_topic(&args);
            println!("{}", format_help(topic));
            std::process::exit(2);
        }
    };
    match command {
        CliCommand::Help(topic) => println!("{}", format_help(topic)),
        CliCommand::Version => println!("{}", update::version_line()),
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
        CliCommand::Install { .. }
        | CliCommand::List
        | CliCommand::Remove { .. }
        | CliCommand::ExtCopy { .. }
        | CliCommand::ExtSync { .. }
        | CliCommand::ExtDiff { .. }
        | CliCommand::ExtRevert { .. } => {
            if let Err(error) = run_ext(command) {
                eprintln!("lh: {error}");
                std::process::exit(1);
            }
        }
        CliCommand::Tui {
            explicit_extensions,
            resume,
        } => {
            if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
                let topic = if resume.is_some() {
                    HelpTopic::Resume
                } else {
                    HelpTopic::Main
                };
                println!("{}", format_help(topic));
                return;
            }
            if let Err(error) = run_tui(explicit_extensions, resume) {
                eprintln!("lh: {error}");
                std::process::exit(1);
            }
        }
    }
}

fn error_help_topic(args: &[String]) -> HelpTopic {
    match args.first().map(String::as_str) {
        Some("resume") => HelpTopic::Resume,
        Some("install") => HelpTopic::Install,
        Some("list") => HelpTopic::List,
        Some("remove") => HelpTopic::Remove,
        Some("exec") => HelpTopic::Exec,
        Some("acp") => HelpTopic::Acp,
        Some("update") => HelpTopic::Update,
        Some("uninstall") => HelpTopic::Uninstall,
        Some("ext") => match args.get(1).map(String::as_str) {
            Some("copy") => HelpTopic::ExtCopy,
            Some("sync") => HelpTopic::ExtSync,
            Some("diff") => HelpTopic::ExtDiff,
            Some("revert") => HelpTopic::ExtRevert,
            _ => HelpTopic::Ext,
        },
        _ => HelpTopic::Main,
    }
}

fn run_ext(command: CliCommand) -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    let cwd = std::env::current_dir().map_err(|error| error.to_string())?;
    let home = paths::home();
    let output = runtime.block_on(run_cli_command(command, &cwd, &home))?;
    if !output.is_empty() {
        println!("{output}");
    }
    Ok(())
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
    resume: Option<lh_cli::ext::ResumeTarget>,
) -> Result<(), String> {
    lh_core::verify_platform_shell().map_err(|error| error.to_string())?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    runtime.block_on(async {
        let mut raw = terminal::RawMode::enter().map_err(|error| error.to_string())?;
        let backend = CrosstermBackend::new(raw.stdout());
        let mut terminal = Terminal::new(backend).map_err(|error| error.to_string())?;

        let (input_tx, input_rx) = mpsc::unbounded_channel();
        let (engine_tx, engine_rx) = mpsc::unbounded_channel();
        spawn_input_reader(input_tx);

        let (state, handles) = startup::initialize(engine_tx, explicit_extensions).await?;
        let result =
            app::run::run(&mut terminal, state, handles, input_rx, engine_rx, resume).await;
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
