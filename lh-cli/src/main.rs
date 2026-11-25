use std::{io::IsTerminal, path::PathBuf};

use lh_cli::{
    app,
    ext::{CliCommand, HelpTopic, format_help, parse_args, run_cli_command},
    paths, startup, terminal,
};
use ratatui::{Terminal, backend::CrosstermBackend};
use rust_i18n::t;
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
        CliCommand::Exec => {
            eprintln!("{}", t!(lh_cli::strings::EXEC_PENDING));
            std::process::exit(2);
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
        } => {
            if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
                println!("{}", format_help(HelpTopic::Main));
                return;
            }
            if let Err(error) = run_tui(explicit_extensions) {
                eprintln!("lh: {error}");
                std::process::exit(1);
            }
        }
    }
}

fn error_help_topic(args: &[String]) -> HelpTopic {
    match args.first().map(String::as_str) {
        Some("install") => HelpTopic::Install,
        Some("list") => HelpTopic::List,
        Some("remove") => HelpTopic::Remove,
        Some("exec") => HelpTopic::Exec,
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

fn run_tui(explicit_extensions: Vec<PathBuf>) -> Result<(), String> {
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
        let result = app::run::run(&mut terminal, state, handles, input_rx, engine_rx).await;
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
