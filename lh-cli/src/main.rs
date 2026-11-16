//! The `lh` binary entry: dispatch subcommands, and start the full-screen TUI
//! when no subcommand is given and both input and output are terminals.

use std::io::IsTerminal;

use lh_cli::{app, startup, terminal};
use ratatui::{Terminal, backend::CrosstermBackend};
use rust_i18n::t;
use tokio::sync::mpsc;

rust_i18n::i18n!("locales");

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h") | Some("--help") | Some("help") => print_usage(),
        Some("exec") => {
            eprintln!("{}", t!(lh_cli::strings::EXEC_PENDING));
            std::process::exit(2);
        }
        Some(other) => {
            eprintln!("{}", t!(lh_cli::strings::UNKNOWN_SUBCOMMAND, name = other));
            print_usage();
            std::process::exit(2);
        }
        None => {
            if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
                print_usage();
                return;
            }
            if let Err(error) = run_tui() {
                eprintln!("lh: {error}");
                std::process::exit(1);
            }
        }
    }
}

fn print_usage() {
    println!("{}", t!(lh_cli::strings::USAGE));
}

fn run_tui() -> Result<(), String> {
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

        let (state, handles) = startup::initialize(engine_tx).await?;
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