use clap::{Args, Subcommand};

use super::{
    args::HelpArgs,
    types::{CliCommand, CliParseError, HelpTopic},
};

#[derive(Debug, Args)]
#[command(disable_help_subcommand = true)]
pub(super) struct StorageArgs {
    #[command(subcommand)]
    command: Option<StorageSubcommand>,
}

#[derive(Debug, Subcommand)]
enum StorageSubcommand {
    Help(HelpArgs),
    Status(StorageStatusArgs),
    Prune(StoragePruneArgs),
}

#[derive(Debug, Args)]
struct StorageStatusArgs {
    #[arg(long = "all-projects")]
    all_projects: bool,
}

#[derive(Debug, Args)]
struct StoragePruneArgs {
    #[arg(long)]
    caches: bool,
    #[arg(long = "all-projects")]
    all_projects: bool,
    #[arg(long = "dry-run")]
    dry_run: bool,
}

impl StorageArgs {
    pub(super) fn into_command(self) -> Result<CliCommand, CliParseError> {
        match self.command {
            None => Ok(CliCommand::StorageStatus {
                all_projects: false,
            }),
            Some(StorageSubcommand::Help(args)) => {
                Ok(CliCommand::Help(parse_storage_help_topic(
                    args.topics.first().map(String::as_str),
                )?))
            }
            Some(StorageSubcommand::Status(args)) => Ok(CliCommand::StorageStatus {
                all_projects: args.all_projects,
            }),
            Some(StorageSubcommand::Prune(args)) => Ok(CliCommand::StoragePrune {
                caches: args.caches,
                all_projects: args.all_projects,
                dry_run: args.dry_run,
            }),
        }
    }
}

pub(super) fn parse_storage_help_topic(topic: Option<&str>) -> Result<HelpTopic, CliParseError> {
    match topic {
        None => Ok(HelpTopic::Storage),
        Some("status") => Ok(HelpTopic::StorageStatus),
        Some("prune") => Ok(HelpTopic::StoragePrune),
        Some(other) => Err(CliParseError::UnknownSubcommand(other.to_owned())),
    }
}
