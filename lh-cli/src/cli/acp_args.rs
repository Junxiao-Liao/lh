use clap::Args;

use super::types::{CliCommand, CliParseError};

#[derive(Debug, Args)]
pub(super) struct AcpArgs {
    #[arg(long)]
    login: bool,
    provider: Option<String>,
}

impl AcpArgs {
    pub(super) fn into_command(self) -> Result<CliCommand, CliParseError> {
        if self.login {
            return Ok(CliCommand::Login {
                provider: self.provider,
            });
        }
        if let Some(arg) = self.provider {
            return Err(CliParseError::UnexpectedArgument(arg));
        }
        Ok(CliCommand::Acp)
    }
}
