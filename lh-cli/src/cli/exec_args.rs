use std::path::PathBuf;

use clap::Args;
use rust_i18n::t;

use super::types::{CliCommand, CliParseError};
use crate::cpu_profile::parse_seconds;
use crate::exec::{ExecOptions, ExecOutputMode};

#[derive(Debug, Args)]
pub(super) struct ExecArgs {
    #[arg(long)]
    json: bool,
    #[arg(long)]
    jsonl: bool,
    #[arg(long = "allow-mutations")]
    allow_mutations: bool,
    #[arg(short = 'q', long)]
    quiet: bool,
    #[arg(long)]
    session: Option<String>,
    #[arg(long)]
    model: Option<String>,
    #[arg(long = "cpu-profile", value_name = "seconds")]
    cpu_profile: Option<String>,
    prompt: Option<String>,
}

impl ExecArgs {
    pub(super) fn into_command(
        self,
        explicit_extensions: Vec<PathBuf>,
    ) -> Result<CliCommand, CliParseError> {
        if self.json && self.jsonl {
            return Err(CliParseError::ConflictingOptions(
                t!("cli.conflict_json_modes").to_string(),
            ));
        }
        let output = if self.jsonl {
            ExecOutputMode::Jsonl
        } else if self.json {
            ExecOutputMode::Json
        } else {
            ExecOutputMode::Text
        };
        let cpu_profile = self
            .cpu_profile
            .as_deref()
            .map(parse_seconds)
            .transpose()
            .map_err(|reason| CliParseError::InvalidValue {
                option: "--cpu-profile",
                reason,
            })?;
        Ok(CliCommand::Exec(ExecOptions {
            output,
            session: self.session,
            allow_mutations: self.allow_mutations,
            prompt: self.prompt,
            model: self.model,
            explicit_extensions,
            quiet: self.quiet,
            cpu_profile,
        }))
    }
}
