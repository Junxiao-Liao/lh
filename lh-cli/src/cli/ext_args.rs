use std::collections::BTreeMap;

use clap::{Args, Subcommand};
use lh_core::api::{config::WriteScope, extensions::InstallScope, mcp::McpTransportKind};
use rust_i18n::t;

use super::{
    args::{HelpArgs, install_scope},
    types::{CliCommand, CliParseError, HelpTopic},
};
use crate::ext::McpSubcommand;

#[derive(Debug, Args)]
pub(super) struct ScopedTargetArgs {
    #[arg(short = 'l', long)]
    local: bool,
    target: Option<String>,
}

impl ScopedTargetArgs {
    pub(super) fn into_parts(
        self,
        missing_label: &str,
    ) -> Result<(String, InstallScope), CliParseError> {
        let Some(target) = self.target else {
            return Err(CliParseError::MissingValue(missing_label.to_owned()));
        };
        Ok((target, install_scope(self.local)))
    }
}

#[derive(Debug, Args)]
#[command(disable_help_subcommand = true)]
pub(super) struct ExtArgs {
    #[command(subcommand)]
    command: Option<ExtSubcommand>,
}

#[derive(Debug, Subcommand)]
enum ExtSubcommand {
    Help(HelpArgs),
    List,
    Enable(ExtEnableArgs),
    Disable(ExtDisableArgs),
    Config(ExtConfigArgs),
    Mcp(ExtMcpArgs),
    New(ScopedTargetArgs),
    Copy(ExtCopyArgs),
    Sync(ExtSyncArgs),
    Diff(ScopedTargetArgs),
    Revert(ScopedTargetArgs),
    Verify(ScopedTargetArgs),
    Inspect(ExtInspectArgs),
}

#[derive(Debug, Args)]
struct ExtScopeFlags {
    #[arg(
        short = 'l',
        long = "project",
        alias = "local",
        overrides_with = "global"
    )]
    project: bool,
    #[arg(long, overrides_with = "project")]
    global: bool,
}

impl ExtScopeFlags {
    fn chosen_scope(&self) -> Option<InstallScope> {
        if self.project {
            Some(InstallScope::Project)
        } else {
            self.global.then_some(InstallScope::User)
        }
    }

    fn write_scope(&self) -> WriteScope {
        if self.project {
            WriteScope::Project
        } else {
            WriteScope::Global
        }
    }
}

#[derive(Debug, Args)]
struct ExtInspectArgs {
    #[command(flatten)]
    scope: ExtScopeFlags,
    name: Option<String>,
}

#[derive(Debug, Args)]
struct ExtEnableArgs {
    #[command(flatten)]
    scope: ExtScopeFlags,
    #[arg(long = "set")]
    sets: Vec<String>,
    name: Option<String>,
}

#[derive(Debug, Args)]
struct ExtDisableArgs {
    #[command(flatten)]
    scope: ExtScopeFlags,
    name: Option<String>,
}

#[derive(Debug, Args)]
struct ExtConfigArgs {
    #[command(flatten)]
    scope: ExtScopeFlags,
    #[arg(long = "set")]
    sets: Vec<String>,
    #[arg(long = "unset")]
    unsets: Vec<String>,
    name: Option<String>,
}

#[derive(Debug, Args)]
#[command(disable_help_subcommand = true)]
struct ExtMcpArgs {
    #[command(subcommand)]
    command: Option<ExtMcpSubcommand>,
}

#[derive(Debug, Subcommand)]
enum ExtMcpSubcommand {
    List,
    Add(ExtMcpAddArgs),
    #[command(alias = "rm")]
    Remove(ExtMcpNamedArgs),
    Enable(ExtMcpNamedArgs),
    Disable(ExtMcpNamedArgs),
    Import(ExtMcpNamedArgs),
    Secret(ExtMcpSecretArgs),
}

#[derive(Debug, Args)]
struct ExtMcpSecretArgs {
    #[arg(long)]
    remove: bool,
    server: Option<String>,
    secret: Option<String>,
}

#[derive(Debug, Args)]
struct ExtMcpNamedArgs {
    #[command(flatten)]
    scope: ExtScopeFlags,
    target: Option<String>,
}

#[derive(Debug, Args)]
struct ExtMcpAddArgs {
    #[command(flatten)]
    scope: ExtScopeFlags,
    #[arg(long)]
    disabled: bool,
    #[arg(long)]
    transport: Option<String>,
    #[arg(long)]
    command: Option<String>,
    #[arg(long = "arg")]
    cmd_args: Vec<String>,
    #[arg(long = "env")]
    env: Vec<String>,
    #[arg(long)]
    cwd: Option<String>,
    #[arg(long)]
    url: Option<String>,
    #[arg(long = "header")]
    headers: Vec<String>,
    #[arg(long = "idle-timeout")]
    idle_timeout_secs: Option<u64>,
    #[arg(long)]
    description: Option<String>,
    name: Option<String>,
    #[arg(last = true)]
    trailing_command: Vec<String>,
}

#[derive(Debug, Args)]
struct ExtCopyArgs {
    #[arg(short = 'l', long)]
    local: bool,
    #[arg(long = "as")]
    as_name: Option<String>,
    name: Option<String>,
}

#[derive(Debug, Args)]
struct ExtSyncArgs {
    #[arg(short = 'l', long)]
    local: bool,
    #[arg(long)]
    official: bool,
    name: Option<String>,
}

impl ExtArgs {
    pub(super) fn into_command(self) -> Result<CliCommand, CliParseError> {
        let Some(command) = self.command else {
            return Ok(CliCommand::Help(HelpTopic::Ext));
        };
        match command {
            ExtSubcommand::Help(args) => {
                let first = match args.topics.first().map(String::as_str) {
                    None => return Ok(CliCommand::Help(HelpTopic::Ext)),
                    Some(topic) => Some(topic),
                };
                Ok(CliCommand::Help(parse_ext_help_topic(first)?))
            }
            ExtSubcommand::List => Ok(CliCommand::ExtList),
            ExtSubcommand::Enable(args) => {
                let name = require_name(args.name, t!("cli.argument_name").as_ref())?;
                let sets = parse_assignments(&args.sets)?;
                Ok(CliCommand::ExtEnable {
                    name,
                    scope: args.scope.write_scope(),
                    sets,
                })
            }
            ExtSubcommand::Disable(args) => {
                let name = require_name(args.name, t!("cli.argument_name").as_ref())?;
                Ok(CliCommand::ExtDisable {
                    name,
                    scope: args.scope.write_scope(),
                })
            }
            ExtSubcommand::Config(args) => {
                let name = require_name(args.name, t!("cli.argument_name").as_ref())?;
                let sets = parse_assignments(&args.sets)?;
                Ok(CliCommand::ExtConfig {
                    name,
                    scope: args.scope.write_scope(),
                    sets,
                    unsets: args.unsets,
                })
            }
            ExtSubcommand::Mcp(args) => args.into_command(),
            ExtSubcommand::New(args) => {
                let (name, scope) = args.into_parts(t!("cli.argument_name").as_ref())?;
                Ok(CliCommand::ExtNew { name, scope })
            }
            ExtSubcommand::Copy(args) => {
                let name = require_name(args.name, t!("cli.argument_name").as_ref())?;
                Ok(CliCommand::ExtCopy {
                    name,
                    scope: install_scope(args.local),
                    as_name: args.as_name,
                })
            }
            ExtSubcommand::Sync(args) => {
                if args.official && (args.local || args.name.is_some()) {
                    return Err(CliParseError::ConflictingOptions(
                        t!("cli.conflict_official_scope").to_string(),
                    ));
                }
                Ok(CliCommand::ExtSync {
                    name: args.name,
                    scope: install_scope(args.local),
                    official: args.official,
                })
            }
            ExtSubcommand::Diff(args) => {
                let (name, scope) = args.into_parts(t!("cli.argument_name").as_ref())?;
                Ok(CliCommand::ExtDiff { name, scope })
            }
            ExtSubcommand::Revert(args) => {
                let (name, scope) = args.into_parts(t!("cli.argument_name").as_ref())?;
                Ok(CliCommand::ExtRevert { name, scope })
            }
            ExtSubcommand::Verify(args) => {
                let (target, scope) = args.into_parts(t!("cli.argument_name_or_path").as_ref())?;
                Ok(CliCommand::ExtVerify { target, scope })
            }
            ExtSubcommand::Inspect(args) => {
                let name = require_name(args.name, t!("cli.argument_name").as_ref())?;
                Ok(CliCommand::ExtInspect {
                    name,
                    scope: args.scope.chosen_scope(),
                })
            }
        }
    }
}

impl ExtMcpArgs {
    fn into_command(self) -> Result<CliCommand, CliParseError> {
        let Some(command) = self.command else {
            return Ok(CliCommand::Help(HelpTopic::ExtMcp));
        };
        let sub = match command {
            ExtMcpSubcommand::List => McpSubcommand::List,
            ExtMcpSubcommand::Add(args) => args.into_subcommand()?,
            ExtMcpSubcommand::Remove(args) => McpSubcommand::Remove {
                name: require_name(args.target, t!("cli.argument_name").as_ref())?,
                scope: args.scope.write_scope(),
            },
            ExtMcpSubcommand::Enable(args) => McpSubcommand::Enable {
                name: require_name(args.target, t!("cli.argument_name").as_ref())?,
                scope: args.scope.write_scope(),
            },
            ExtMcpSubcommand::Disable(args) => McpSubcommand::Disable {
                name: require_name(args.target, t!("cli.argument_name").as_ref())?,
                scope: args.scope.write_scope(),
            },
            ExtMcpSubcommand::Import(args) => McpSubcommand::Import {
                path: require_name(args.target, t!("cli.argument_path").as_ref())?,
                scope: args.scope.write_scope(),
            },
            ExtMcpSubcommand::Secret(args) => args.into_subcommand()?,
        };
        Ok(CliCommand::ExtMcp(sub))
    }
}

impl ExtMcpSecretArgs {
    fn into_subcommand(self) -> Result<McpSubcommand, CliParseError> {
        let server = require_name(self.server, t!("cli.argument_name").as_ref())?;
        let secret = require_name(self.secret, t!("cli.argument_secret").as_ref())?;
        Ok(if self.remove {
            McpSubcommand::RemoveSecret { server, secret }
        } else {
            McpSubcommand::StoreSecret { server, secret }
        })
    }
}

impl ExtMcpAddArgs {
    fn into_subcommand(self) -> Result<McpSubcommand, CliParseError> {
        let name = require_name(self.name, t!("cli.argument_name").as_ref())?;
        let transport = match self.transport {
            Some(raw) => {
                Some(McpTransportKind::parse(&raw).ok_or(CliParseError::UnexpectedArgument(raw))?)
            }
            None => None,
        };
        let env: BTreeMap<String, String> = parse_assignments(&self.env)?.into_iter().collect();
        let headers: BTreeMap<String, String> =
            parse_assignments(&self.headers)?.into_iter().collect();
        let mut command = self.command;
        let mut args = self.cmd_args;
        if let Some((first, tail)) = self.trailing_command.split_first() {
            command = Some(first.clone());
            args.extend(tail.iter().cloned());
        }
        Ok(McpSubcommand::Add {
            name,
            scope: self.scope.write_scope(),
            transport,
            command,
            args,
            env,
            cwd: self.cwd,
            url: self.url,
            headers,
            enabled: !self.disabled,
            idle_timeout_secs: self.idle_timeout_secs,
            description: self.description,
        })
    }
}

pub(super) fn parse_ext_help_topic(topic: Option<&str>) -> Result<HelpTopic, CliParseError> {
    match topic {
        None => Ok(HelpTopic::Ext),
        Some("list") => Ok(HelpTopic::ExtList),
        Some("enable") => Ok(HelpTopic::ExtEnable),
        Some("disable") => Ok(HelpTopic::ExtDisable),
        Some("config") => Ok(HelpTopic::ExtConfig),
        Some("mcp") => Ok(HelpTopic::ExtMcp),
        Some("new") => Ok(HelpTopic::ExtNew),
        Some("copy") => Ok(HelpTopic::ExtCopy),
        Some("sync") => Ok(HelpTopic::ExtSync),
        Some("diff") => Ok(HelpTopic::ExtDiff),
        Some("revert") => Ok(HelpTopic::ExtRevert),
        Some("verify") => Ok(HelpTopic::ExtVerify),
        Some("inspect") => Ok(HelpTopic::ExtInspect),
        Some(other) => Err(CliParseError::UnknownExtSubcommand(other.to_owned())),
    }
}

fn require_name(name: Option<String>, usage: &str) -> Result<String, CliParseError> {
    name.ok_or_else(|| CliParseError::MissingValue(usage.to_owned()))
}

fn parse_assignments(raw_items: &[String]) -> Result<Vec<(String, String)>, CliParseError> {
    raw_items
        .iter()
        .map(|raw| parse_key_value_assignment(raw))
        .collect()
}

fn parse_key_value_assignment(raw: &str) -> Result<(String, String), CliParseError> {
    let Some((key, value)) = raw.split_once('=') else {
        return Err(CliParseError::UnexpectedArgument(raw.to_owned()));
    };
    let key = key.trim();
    if key.is_empty() {
        return Err(CliParseError::MissingValue("--set key=value".to_owned()));
    }
    Ok((key.to_owned(), value.to_owned()))
}
