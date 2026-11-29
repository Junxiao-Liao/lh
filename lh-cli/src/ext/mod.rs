mod cli_parse;
mod format;
mod official;
mod run;
pub mod strings;

pub use cli_parse::{CliCommand, CliParseError, HelpTopic, ResumeTarget, parse_args};
pub use format::{
    format_copied, format_diff, format_help, format_installed, format_listed, format_removed,
    format_reverted, format_synced,
};
pub use official::{
    OFFICIAL_EXTENSIONS, OfficialSyncReport, ensure_auto_installed, format_official_sync_summary,
    install_official, parse_official_spec, reconcile_official_extensions,
};
pub use run::run_cli_command;
