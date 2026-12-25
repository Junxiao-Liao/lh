use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use lh_core::api::extensions::InstallScope;
use rust_i18n::t;

use super::{
    acp_args::AcpArgs,
    exec_args::ExecArgs,
    ext_args::{ExtArgs, ScopedTargetArgs},
    storage_args::StorageArgs,
    types::{CliCommand, CliParseError, HelpTopic, ResumeTarget},
};
use crate::update::{UninstallOptions, UpdateOptions};

#[derive(Debug, Parser)]
#[command(name = "lh", version, disable_help_subcommand = true)]
pub(super) struct Cli {
    #[arg(short = 'e', long = "ext", alias = "extension", global = true)]
    pub(super) explicit_extensions: Vec<PathBuf>,
    #[arg(long = "no-alt-screen", global = true)]
    pub(super) no_alt_screen: bool,
    pub(super) initial_prompt: Option<String>,
    #[command(subcommand)]
    pub(super) command: Option<RootSubcommand>,
}

#[derive(Debug, Subcommand)]
pub(super) enum RootSubcommand {
    Help(HelpArgs),
    Resume(ResumeArgs),
    Login(LoginArgs),
    Exec(ExecArgs),
    Acp(AcpArgs),
    Sandbox(SandboxArgs),
    Storage(StorageArgs),
    Update(UpdateArgs),
    Uninstall(UninstallArgs),
    Install(ScopedTargetArgs),
    List,
    Remove(ScopedTargetArgs),
    Ext(ExtArgs),
}

#[derive(Debug, Args)]
pub(super) struct HelpArgs {
    #[arg(trailing_var_arg = true)]
    pub(super) topics: Vec<String>,
}

#[derive(Debug, Args)]
pub(super) struct ResumeArgs {
    #[arg(long)]
    last: bool,
    session: Option<String>,
}

#[derive(Debug, Args)]
pub(super) struct LoginArgs {
    provider: Option<String>,
}

#[derive(Debug, Args)]
#[command(disable_help_subcommand = true)]
pub(super) struct SandboxArgs {
    #[command(subcommand)]
    command: Option<SandboxSubcommand>,
}

#[derive(Debug, Subcommand)]
enum SandboxSubcommand {
    Help(HelpArgs),
    Setup(SandboxSetupArgs),
}

#[derive(Debug, Args)]
struct SandboxSetupArgs {
    #[arg(long)]
    image: Option<String>,
}

#[derive(Debug, Args)]
#[command(disable_version_flag = true)]
pub(super) struct UpdateArgs {
    #[arg(long = "check")]
    check_only: bool,
    #[arg(long)]
    version: Option<String>,
}

#[derive(Debug, Args)]
pub(super) struct UninstallArgs {
    #[arg(short = 'y', long)]
    yes: bool,
    #[arg(long = "remove-data", alias = "purge")]
    remove_data: bool,
}

impl Cli {
    pub(super) fn into_command(self) -> Result<CliCommand, CliParseError> {
        let Some(command) = self.command else {
            return Ok(CliCommand::Tui {
                explicit_extensions: self.explicit_extensions,
                resume: None,
                alt_screen: !self.no_alt_screen,
                initial_prompt: self.initial_prompt,
            });
        };
        if let Some(prompt) = self.initial_prompt {
            return Err(CliParseError::UnexpectedArgument(prompt));
        }
        let has_ext = !self.explicit_extensions.is_empty();
        let reject_tui_flags = || {
            if self.no_alt_screen {
                return Err(CliParseError::UnknownOption("--no-alt-screen".to_owned()));
            }
            if has_ext {
                return Err(CliParseError::UnknownOption("--ext".to_owned()));
            }
            Ok(())
        };
        match command {
            RootSubcommand::Resume(args) => {
                let target = if args.last && args.session.is_some() {
                    return Err(CliParseError::UnexpectedArgument("--last".to_owned()));
                } else if args.last {
                    ResumeTarget::Last
                } else if let Some(id) = args.session {
                    ResumeTarget::Session(id)
                } else {
                    ResumeTarget::Picker
                };
                Ok(CliCommand::Tui {
                    explicit_extensions: self.explicit_extensions,
                    resume: Some(target),
                    alt_screen: !self.no_alt_screen,
                    initial_prompt: None,
                })
            }
            RootSubcommand::Exec(args) => {
                if self.no_alt_screen {
                    return Err(CliParseError::UnknownOption("--no-alt-screen".to_owned()));
                }
                args.into_command(self.explicit_extensions)
            }
            RootSubcommand::Help(args) => {
                reject_tui_flags()?;
                parse_help_topics(&args.topics)
            }
            RootSubcommand::Login(args) => {
                reject_tui_flags()?;
                Ok(CliCommand::Login {
                    provider: args.provider,
                })
            }
            RootSubcommand::Acp(args) => {
                reject_tui_flags()?;
                args.into_command()
            }
            RootSubcommand::Sandbox(args) => {
                reject_tui_flags()?;
                args.into_command()
            }
            RootSubcommand::Storage(args) => {
                reject_tui_flags()?;
                args.into_command()
            }
            RootSubcommand::Update(args) => {
                reject_tui_flags()?;
                Ok(CliCommand::Update(UpdateOptions {
                    version: args.version,
                    check_only: args.check_only,
                }))
            }
            RootSubcommand::Uninstall(args) => {
                reject_tui_flags()?;
                Ok(CliCommand::Uninstall(UninstallOptions {
                    yes: args.yes,
                    remove_data: args.remove_data,
                }))
            }
            RootSubcommand::Install(args) => {
                reject_tui_flags()?;
                let (source, scope) = args.into_parts(t!("cli.argument_source").as_ref())?;
                Ok(CliCommand::Install { source, scope })
            }
            RootSubcommand::List => {
                reject_tui_flags()?;
                Ok(CliCommand::List)
            }
            RootSubcommand::Remove(args) => {
                reject_tui_flags()?;
                let (target, scope) =
                    args.into_parts(t!("cli.argument_name_or_source").as_ref())?;
                Ok(CliCommand::Remove { target, scope })
            }
            RootSubcommand::Ext(args) => {
                reject_tui_flags()?;
                args.into_command()
            }
        }
    }
}

impl SandboxArgs {
    fn into_command(self) -> Result<CliCommand, CliParseError> {
        match self.command {
            None => Ok(CliCommand::Help(HelpTopic::Sandbox)),
            Some(SandboxSubcommand::Help(args)) => match args.topics.first().map(String::as_str) {
                None => Ok(CliCommand::Help(HelpTopic::Sandbox)),
                Some("setup") => Ok(CliCommand::Help(HelpTopic::SandboxSetup)),
                Some(other) => Err(CliParseError::UnknownSubcommand(other.to_owned())),
            },
            Some(SandboxSubcommand::Setup(args)) => {
                Ok(CliCommand::SandboxSetup { image: args.image })
            }
        }
    }
}

fn parse_help_topics(topics: &[String]) -> Result<CliCommand, CliParseError> {
    let Some(topic) = topics.first().map(String::as_str) else {
        return Ok(CliCommand::Help(HelpTopic::Main));
    };
    let resolved = match topic {
        "-h" | "--help" | "help" => HelpTopic::Help,
        "resume" => HelpTopic::Resume,
        "login" => HelpTopic::Login,
        "install" => HelpTopic::Install,
        "list" => HelpTopic::List,
        "remove" => HelpTopic::Remove,
        "exec" => HelpTopic::Exec,
        "acp" => HelpTopic::Acp,
        "update" => HelpTopic::Update,
        "uninstall" => HelpTopic::Uninstall,
        "sandbox" => match topics.get(1).map(String::as_str) {
            None => HelpTopic::Sandbox,
            Some("setup") => HelpTopic::SandboxSetup,
            Some(other) => return Err(CliParseError::UnknownSubcommand(other.to_owned())),
        },
        "storage" => {
            super::storage_args::parse_storage_help_topic(topics.get(1).map(String::as_str))?
        }
        "ext" => super::ext_args::parse_ext_help_topic(topics.get(1).map(String::as_str))?,
        other => return Err(CliParseError::UnknownSubcommand(other.to_owned())),
    };
    Ok(CliCommand::Help(resolved))
}

pub(super) fn install_scope(local: bool) -> InstallScope {
    if local {
        InstallScope::Project
    } else {
        InstallScope::User
    }
}
