use std::path::PathBuf;

use lh_core::InstallScope;
use rust_i18n::t;

use super::strings::{MISSING_VALUE, UNEXPECTED_ARG, UNKNOWN_OPTION, UNKNOWN_SUBCOMMAND};

use crate::{
    exec::{ExecOptions, ExecOutputMode},
    update::{UninstallOptions, UpdateOptions},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelpTopic {
    Main,
    Resume,
    Install,
    List,
    Remove,
    Ext,
    ExtCopy,
    ExtSync,
    ExtDiff,
    ExtRevert,
    Exec,
    Acp,
    Update,
    Uninstall,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResumeTarget {
    Picker,
    Last,
    Session(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliCommand {
    Tui {
        explicit_extensions: Vec<PathBuf>,
        resume: Option<ResumeTarget>,
    },
    Help(HelpTopic),
    Version,
    Update(UpdateOptions),
    Uninstall(UninstallOptions),
    Exec(ExecOptions),
    Acp,
    Install {
        source: String,
        scope: InstallScope,
    },
    List,
    Remove {
        target: String,
        scope: InstallScope,
    },
    ExtCopy {
        name: String,
        scope: InstallScope,
        as_name: Option<String>,
    },
    ExtSync {
        name: Option<String>,
        scope: InstallScope,
    },
    ExtDiff {
        name: String,
        scope: InstallScope,
    },
    ExtRevert {
        name: String,
        scope: InstallScope,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliParseError {
    UnknownSubcommand(String),
    UnknownExtSubcommand(String),
    UnknownOption(String),
    MissingValue(String),
    UnexpectedArgument(String),
}

impl std::fmt::Display for CliParseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::UnknownSubcommand(name) => {
                t!(crate::strings::UNKNOWN_SUBCOMMAND, name = name.as_str()).to_string()
            }
            Self::UnknownExtSubcommand(name) => {
                t!(UNKNOWN_SUBCOMMAND, name = name.as_str()).to_string()
            }
            Self::UnknownOption(option) => {
                t!(UNKNOWN_OPTION, option = option.as_str()).to_string()
            }
            Self::MissingValue(item) => t!(MISSING_VALUE, item = item.as_str()).to_string(),
            Self::UnexpectedArgument(arg) => t!(UNEXPECTED_ARG, arg = arg.as_str()).to_string(),
        };
        formatter.write_str(&text)
    }
}

impl std::error::Error for CliParseError {}

pub fn parse_args(args: &[String]) -> Result<CliCommand, CliParseError> {
    let Some(first) = args.first().map(String::as_str) else {
        return Ok(CliCommand::Tui {
            explicit_extensions: Vec::new(),
            resume: None,
        });
    };
    match first {
        "-h" | "--help" => Ok(CliCommand::Help(HelpTopic::Main)),
        "-V" | "--version" => Ok(CliCommand::Version),
        "help" => parse_help(&args[1..]),
        "resume" => parse_resume(&args[1..]),
        "exec" => parse_exec(&args[1..]),
        "acp" => parse_acp(&args[1..]),
        "update" => parse_update(&args[1..]),
        "uninstall" => parse_uninstall(&args[1..]),
        "install" => parse_install(&args[1..]),
        "list" => parse_list(&args[1..]),
        "remove" => parse_remove(&args[1..]),
        "ext" => parse_ext(&args[1..]),
        option if option.starts_with('-') => parse_tui_flags(args),
        other => Err(CliParseError::UnknownSubcommand(other.to_owned())),
    }
}

fn parse_help(args: &[String]) -> Result<CliCommand, CliParseError> {
    let Some(topic) = args.first().map(String::as_str) else {
        return Ok(CliCommand::Help(HelpTopic::Main));
    };
    match topic {
        "resume" => Ok(CliCommand::Help(HelpTopic::Resume)),
        "install" => Ok(CliCommand::Help(HelpTopic::Install)),
        "list" => Ok(CliCommand::Help(HelpTopic::List)),
        "remove" => Ok(CliCommand::Help(HelpTopic::Remove)),
        "exec" => Ok(CliCommand::Help(HelpTopic::Exec)),
        "acp" => Ok(CliCommand::Help(HelpTopic::Acp)),
        "update" => Ok(CliCommand::Help(HelpTopic::Update)),
        "uninstall" => Ok(CliCommand::Help(HelpTopic::Uninstall)),
        "ext" => match args.get(1).map(String::as_str) {
            None => Ok(CliCommand::Help(HelpTopic::Ext)),
            Some("copy") => Ok(CliCommand::Help(HelpTopic::ExtCopy)),
            Some("sync") => Ok(CliCommand::Help(HelpTopic::ExtSync)),
            Some("diff") => Ok(CliCommand::Help(HelpTopic::ExtDiff)),
            Some("revert") => Ok(CliCommand::Help(HelpTopic::ExtRevert)),
            Some(other) => Err(CliParseError::UnknownExtSubcommand(other.to_owned())),
        },
        other => Err(CliParseError::UnknownSubcommand(other.to_owned())),
    }
}

fn parse_exec(args: &[String]) -> Result<CliCommand, CliParseError> {
    let mut output = ExecOutputMode::Text;
    let mut saw_json = false;
    let mut saw_jsonl = false;
    let mut session: Option<String> = None;
    let mut allow_mutations = false;
    let mut prompt: Option<String> = None;
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::Exec)),
            "--json" => {
                if saw_jsonl {
                    return Err(CliParseError::UnexpectedArgument("--json".to_owned()));
                }
                saw_json = true;
                output = ExecOutputMode::Json;
                index += 1;
            }
            "--jsonl" => {
                if saw_json {
                    return Err(CliParseError::UnexpectedArgument("--jsonl".to_owned()));
                }
                saw_jsonl = true;
                output = ExecOutputMode::Jsonl;
                index += 1;
            }
            "--allow-mutations" => {
                allow_mutations = true;
                index += 1;
            }
            "--session" => {
                let Some(value) = args.get(index + 1) else {
                    return Err(CliParseError::MissingValue("--session".to_owned()));
                };
                if value.starts_with('-') {
                    return Err(CliParseError::MissingValue("--session".to_owned()));
                }
                session = Some(value.clone());
                index += 2;
            }
            "--" => {
                let rest = &args[index + 1..];
                if rest.len() > 1 {
                    return Err(CliParseError::UnexpectedArgument(rest[1].clone()));
                }
                if let Some(value) = rest.first() {
                    if prompt.is_some() {
                        return Err(CliParseError::UnexpectedArgument(value.clone()));
                    }
                    prompt = Some(value.clone());
                }
                break;
            }
            other if other.starts_with('-') => {
                return Err(CliParseError::UnknownOption(other.to_owned()));
            }
            other => {
                if prompt.is_some() {
                    return Err(CliParseError::UnexpectedArgument(other.to_owned()));
                }
                prompt = Some(other.to_owned());
                index += 1;
            }
        }
    }
    Ok(CliCommand::Exec(ExecOptions {
        output,
        session,
        allow_mutations,
        prompt,
    }))
}

fn parse_acp(args: &[String]) -> Result<CliCommand, CliParseError> {
    if let Some(first) = args.first() {
        return match first.as_str() {
            "-h" | "--help" => Ok(CliCommand::Help(HelpTopic::Acp)),
            other if other.starts_with('-') => Err(CliParseError::UnknownOption(other.to_owned())),
            other => Err(CliParseError::UnexpectedArgument(other.to_owned())),
        };
    }
    Ok(CliCommand::Acp)
}

fn parse_update(args: &[String]) -> Result<CliCommand, CliParseError> {
    let mut version: Option<String> = None;
    let mut check_only = false;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::Update)),
            "--check" => {
                check_only = true;
                index += 1;
            }
            "--version" => {
                let Some(value) = args.get(index + 1) else {
                    return Err(CliParseError::MissingValue("--version".to_owned()));
                };
                if value.starts_with('-') {
                    return Err(CliParseError::MissingValue("--version".to_owned()));
                }
                version = Some(value.clone());
                index += 2;
            }
            other if other.starts_with("--version=") => {
                let value = &other["--version=".len()..];
                if value.is_empty() {
                    return Err(CliParseError::MissingValue("--version".to_owned()));
                }
                version = Some(value.to_owned());
                index += 1;
            }
            other if other.starts_with('-') => {
                return Err(CliParseError::UnknownOption(other.to_owned()));
            }
            other => return Err(CliParseError::UnexpectedArgument(other.to_owned())),
        }
    }
    Ok(CliCommand::Update(UpdateOptions {
        version,
        check_only,
    }))
}

fn parse_uninstall(args: &[String]) -> Result<CliCommand, CliParseError> {
    if let Some(first) = args.first() {
        return match first.as_str() {
            "-h" | "--help" => Ok(CliCommand::Help(HelpTopic::Uninstall)),
            other if other.starts_with('-') => Err(CliParseError::UnknownOption(other.to_owned())),
            other => Err(CliParseError::UnexpectedArgument(other.to_owned())),
        };
    }
    Ok(CliCommand::Uninstall(UninstallOptions {}))
}

fn parse_resume(args: &[String]) -> Result<CliCommand, CliParseError> {
    let mut explicit_extensions = Vec::new();
    let mut last = false;
    let mut session: Option<String> = None;
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::Resume)),
            "--last" => {
                if session.is_some() {
                    return Err(CliParseError::UnexpectedArgument(arg.to_owned()));
                }
                last = true;
                index += 1;
            }
            "-e" | "--ext" | "--extension" => {
                let Some(value) = args.get(index + 1) else {
                    return Err(CliParseError::MissingValue(arg.to_owned()));
                };
                if value.starts_with('-') {
                    return Err(CliParseError::MissingValue(arg.to_owned()));
                }
                explicit_extensions.push(PathBuf::from(value));
                index += 2;
            }
            other if other.starts_with('-') => {
                return Err(CliParseError::UnknownOption(other.to_owned()));
            }
            other => {
                if last || session.is_some() {
                    return Err(CliParseError::UnexpectedArgument(other.to_owned()));
                }
                session = Some(other.to_owned());
                index += 1;
            }
        }
    }
    let target = if last {
        ResumeTarget::Last
    } else if let Some(id) = session {
        ResumeTarget::Session(id)
    } else {
        ResumeTarget::Picker
    };
    Ok(CliCommand::Tui {
        explicit_extensions,
        resume: Some(target),
    })
}

fn parse_tui_flags(args: &[String]) -> Result<CliCommand, CliParseError> {
    let mut explicit_extensions = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::Main)),
            "-e" | "--ext" | "--extension" => {
                let Some(value) = args.get(index + 1) else {
                    return Err(CliParseError::MissingValue(arg.to_owned()));
                };
                if value.starts_with('-') {
                    return Err(CliParseError::MissingValue(arg.to_owned()));
                }
                explicit_extensions.push(PathBuf::from(value));
                index += 2;
            }
            other if other.starts_with('-') => {
                return Err(CliParseError::UnknownOption(other.to_owned()));
            }
            other => return Err(CliParseError::UnexpectedArgument(other.to_owned())),
        }
    }
    Ok(CliCommand::Tui {
        explicit_extensions,
        resume: None,
    })
}

fn parse_install(args: &[String]) -> Result<CliCommand, CliParseError> {
    let mut scope = InstallScope::User;
    let mut source: Option<String> = None;
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::Install)),
            "-l" | "--local" => scope = InstallScope::Project,
            other if other.starts_with('-') => {
                return Err(CliParseError::UnknownOption(other.to_owned()));
            }
            other => {
                if source.is_some() {
                    return Err(CliParseError::UnexpectedArgument(other.to_owned()));
                }
                source = Some(other.to_owned());
            }
        }
    }
    let Some(source) = source else {
        return Err(CliParseError::MissingValue("install <source>".to_owned()));
    };
    Ok(CliCommand::Install { source, scope })
}

fn parse_list(args: &[String]) -> Result<CliCommand, CliParseError> {
    if let Some(arg) = args.first() {
        return match arg.as_str() {
            "-h" | "--help" => Ok(CliCommand::Help(HelpTopic::List)),
            other if other.starts_with('-') => Err(CliParseError::UnknownOption(other.to_owned())),
            other => Err(CliParseError::UnexpectedArgument(other.to_owned())),
        };
    }
    Ok(CliCommand::List)
}

fn parse_remove(args: &[String]) -> Result<CliCommand, CliParseError> {
    let mut scope = InstallScope::User;
    let mut target: Option<String> = None;
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::Remove)),
            "-l" | "--local" => scope = InstallScope::Project,
            other if other.starts_with('-') => {
                return Err(CliParseError::UnknownOption(other.to_owned()));
            }
            other => {
                if target.is_some() {
                    return Err(CliParseError::UnexpectedArgument(other.to_owned()));
                }
                target = Some(other.to_owned());
            }
        }
    }
    let Some(target) = target else {
        return Err(CliParseError::MissingValue(
            "remove <name-or-source>".to_owned(),
        ));
    };
    Ok(CliCommand::Remove { target, scope })
}

fn parse_ext(args: &[String]) -> Result<CliCommand, CliParseError> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Ok(CliCommand::Help(HelpTopic::Ext));
    };
    match sub {
        "-h" | "--help" => Ok(CliCommand::Help(HelpTopic::Ext)),
        "help" => match args.get(1).map(String::as_str) {
            None => Ok(CliCommand::Help(HelpTopic::Ext)),
            Some("copy") => Ok(CliCommand::Help(HelpTopic::ExtCopy)),
            Some("sync") => Ok(CliCommand::Help(HelpTopic::ExtSync)),
            Some("diff") => Ok(CliCommand::Help(HelpTopic::ExtDiff)),
            Some("revert") => Ok(CliCommand::Help(HelpTopic::ExtRevert)),
            Some(other) => Err(CliParseError::UnknownExtSubcommand(other.to_owned())),
        },
        "copy" => parse_ext_copy(&args[1..]),
        "sync" => parse_ext_sync(&args[1..]),
        "diff" => parse_ext_diff(&args[1..]),
        "revert" => parse_ext_revert(&args[1..]),
        other => Err(CliParseError::UnknownExtSubcommand(other.to_owned())),
    }
}

fn parse_ext_copy(args: &[String]) -> Result<CliCommand, CliParseError> {
    let mut scope = InstallScope::User;
    let mut name: Option<String> = None;
    let mut as_name: Option<String> = None;
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::ExtCopy)),
            "-l" | "--local" => {
                scope = InstallScope::Project;
                index += 1;
            }
            "--as" => {
                let Some(value) = args.get(index + 1) else {
                    return Err(CliParseError::MissingValue("--as".to_owned()));
                };
                if value.starts_with('-') {
                    return Err(CliParseError::MissingValue("--as".to_owned()));
                }
                as_name = Some(value.clone());
                index += 2;
            }
            other if other.starts_with('-') => {
                return Err(CliParseError::UnknownOption(other.to_owned()));
            }
            other => {
                if name.is_some() {
                    return Err(CliParseError::UnexpectedArgument(other.to_owned()));
                }
                name = Some(other.to_owned());
                index += 1;
            }
        }
    }
    let Some(name) = name else {
        return Err(CliParseError::MissingValue("ext copy <name>".to_owned()));
    };
    Ok(CliCommand::ExtCopy {
        name,
        scope,
        as_name,
    })
}

fn parse_ext_sync(args: &[String]) -> Result<CliCommand, CliParseError> {
    let mut scope = InstallScope::User;
    let mut name: Option<String> = None;
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::ExtSync)),
            "-l" | "--local" => scope = InstallScope::Project,
            other if other.starts_with('-') => {
                return Err(CliParseError::UnknownOption(other.to_owned()));
            }
            other => {
                if name.is_some() {
                    return Err(CliParseError::UnexpectedArgument(other.to_owned()));
                }
                name = Some(other.to_owned());
            }
        }
    }
    Ok(CliCommand::ExtSync { name, scope })
}

fn parse_ext_diff(args: &[String]) -> Result<CliCommand, CliParseError> {
    let mut scope = InstallScope::User;
    let mut name: Option<String> = None;
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::ExtDiff)),
            "-l" | "--local" => scope = InstallScope::Project,
            other if other.starts_with('-') => {
                return Err(CliParseError::UnknownOption(other.to_owned()));
            }
            other => {
                if name.is_some() {
                    return Err(CliParseError::UnexpectedArgument(other.to_owned()));
                }
                name = Some(other.to_owned());
            }
        }
    }
    let Some(name) = name else {
        return Err(CliParseError::MissingValue("ext diff <name>".to_owned()));
    };
    Ok(CliCommand::ExtDiff { name, scope })
}

fn parse_ext_revert(args: &[String]) -> Result<CliCommand, CliParseError> {
    let mut scope = InstallScope::User;
    let mut name: Option<String> = None;
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::ExtRevert)),
            "-l" | "--local" => scope = InstallScope::Project,
            other if other.starts_with('-') => {
                return Err(CliParseError::UnknownOption(other.to_owned()));
            }
            other => {
                if name.is_some() {
                    return Err(CliParseError::UnexpectedArgument(other.to_owned()));
                }
                name = Some(other.to_owned());
            }
        }
    }
    let Some(name) = name else {
        return Err(CliParseError::MissingValue("ext revert <name>".to_owned()));
    };
    Ok(CliCommand::ExtRevert { name, scope })
}
