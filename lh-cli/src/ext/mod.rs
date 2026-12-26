mod mcp;
mod mcp_secret;
mod official;
mod official_catalog;
mod output;
mod run;
pub mod strings;

pub use mcp::McpSubcommand;

pub(crate) use official::directories_left_out_of_updates;
pub use official::{
    OfficialSyncReport, ensure_auto_installed, format_official_sync_summary, install_official,
    parse_official_spec, reconcile_official_extensions,
    reconcile_official_extensions_with_progress,
};
pub use official_catalog::{OFFICIAL_EXTENSIONS, is_official_extension};
pub(crate) use output::left_out_links_text;
pub use output::{
    format_copied, format_diff, format_installed, format_removed, format_reverted, format_synced,
};
pub(crate) use run::write_to_install_scope;
pub use run::{run_cli_command, try_run_sync_cli_command};
