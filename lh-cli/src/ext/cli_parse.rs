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
    Help,
    Resume,
    Install,
    List,
    Remove,
    Ext,
    ExtNew,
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
        alt_screen: bool,
        initial_prompt: Option<String>,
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
    ExtNew {
        name: String,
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
        official: bool,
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
    ConflictingOptions(String),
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
            Self::ConflictingOptions(detail) => detail.clone(),
        };
        formatter.write_str(&text)
    }
}

impl std::error::Error for CliParseError {}

pub fn parse_args(args: &[String]) -> Result<CliCommand, CliParseError> {
    let mut explicit_extensions = Vec::new();
    let mut alt_screen = true;
    let mut index = 0usize;

    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::Main)),
            "-V" | "--version" => return Ok(CliCommand::Version),
            "--no-alt-screen" => {
                alt_screen = false;
                index += 1;
            }
            "-e" | "--ext" | "--extension" => {
                let value = take_option_value(args, index, arg)?;
                explicit_extensions.push(PathBuf::from(value));
                index += 2;
            }
            other if other.starts_with("--ext=") || other.starts_with("--extension=") => {
                let value = split_inline_value(other)?;
                explicit_extensions.push(PathBuf::from(value));
                index += 1;
            }
            "--" => {
                let rest = &args[index + 1..];
                if rest.len() > 1 {
                    return Err(CliParseError::UnexpectedArgument(rest[1].clone()));
                }
                return Ok(CliCommand::Tui {
                    explicit_extensions,
                    resume: None,
                    alt_screen,
                    initial_prompt: rest.first().cloned(),
                });
            }
            other if other.starts_with('-') => {
                return Err(CliParseError::UnknownOption(other.to_owned()));
            }
            subcommand => {
                let rest = &args[index + 1..];
                return match subcommand {
                    "help" => parse_help(rest),
                    "resume" => parse_resume(rest, explicit_extensions, alt_screen),
                    "exec" => parse_exec(rest, explicit_extensions),
                    "acp" => parse_acp(rest),
                    "update" => parse_update(rest),
                    "uninstall" => parse_uninstall(rest),
                    "install" => parse_install(rest),
                    "list" => parse_list(rest),
                    "remove" => parse_remove(rest),
                    "ext" => parse_ext(rest),
                    prompt => {
                        parse_tui_tail(rest, explicit_extensions, alt_screen, Some(prompt.to_owned()))
                    }
                };
            }
        }
    }

    Ok(CliCommand::Tui {
        explicit_extensions,
        resume: None,
        alt_screen,
        initial_prompt: None,
    })
}

fn parse_tui_tail(
    args: &[String],
    mut explicit_extensions: Vec<PathBuf>,
    mut alt_screen: bool,
    mut initial_prompt: Option<String>,
) -> Result<CliCommand, CliParseError> {
    let mut index = 0usize;
    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::Main)),
            "--no-alt-screen" => {
                alt_screen = false;
                index += 1;
            }
            "-e" | "--ext" | "--extension" => {
                let value = take_option_value(args, index, arg)?;
                explicit_extensions.push(PathBuf::from(value));
                index += 2;
            }
            other if other.starts_with("--ext=") || other.starts_with("--extension=") => {
                let value = split_inline_value(other)?;
                explicit_extensions.push(PathBuf::from(value));
                index += 1;
            }
            other if other.starts_with('-') => {
                return Err(CliParseError::UnknownOption(other.to_owned()));
            }
            other => {
                if initial_prompt.is_some() {
                    return Err(CliParseError::UnexpectedArgument(other.to_owned()));
                }
                initial_prompt = Some(other.to_owned());
                index += 1;
            }
        }
    }
    Ok(CliCommand::Tui {
        explicit_extensions,
        resume: None,
        alt_screen,
        initial_prompt,
    })
}

fn parse_help(args: &[String]) -> Result<CliCommand, CliParseError> {
    let Some(topic) = args.first().map(String::as_str) else {
        return Ok(CliCommand::Help(HelpTopic::Main));
    };
    match topic {
        "-h" | "--help" | "help" => Ok(CliCommand::Help(HelpTopic::Help)),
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
            Some("new") => Ok(CliCommand::Help(HelpTopic::ExtNew)),
            Some("copy") => Ok(CliCommand::Help(HelpTopic::ExtCopy)),
            Some("sync") => Ok(CliCommand::Help(HelpTopic::ExtSync)),
            Some("diff") => Ok(CliCommand::Help(HelpTopic::ExtDiff)),
            Some("revert") => Ok(CliCommand::Help(HelpTopic::ExtRevert)),
            Some(other) => Err(CliParseError::UnknownExtSubcommand(other.to_owned())),
        },
        other => Err(CliParseError::UnknownSubcommand(other.to_owned())),
    }
}

fn parse_exec(
    args: &[String],
    mut explicit_extensions: Vec<PathBuf>,
) -> Result<CliCommand, CliParseError> {
    let mut output = ExecOutputMode::Text;
    let mut saw_json = false;
    let mut saw_jsonl = false;
    let mut session: Option<String> = None;
    let mut model: Option<String> = None;
    let mut allow_mutations = false;
    let mut quiet = false;
    let mut prompt: Option<String> = None;
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::Exec)),
            "--json" => {
                if saw_jsonl {
                    return Err(CliParseError::ConflictingOptions(
                        "--json and --jsonl cannot be used together".to_owned(),
                    ));
                }
                saw_json = true;
                output = ExecOutputMode::Json;
                index += 1;
            }
            "--jsonl" => {
                if saw_json {
                    return Err(CliParseError::ConflictingOptions(
                        "--json and --jsonl cannot be used together".to_owned(),
                    ));
                }
                saw_jsonl = true;
                output = ExecOutputMode::Jsonl;
                index += 1;
            }
            "--allow-mutations" => {
                allow_mutations = true;
                index += 1;
            }
            "-q" | "--quiet" => {
                quiet = true;
                index += 1;
            }
            "--session" => {
                session = Some(take_option_value(args, index, "--session")?);
                index += 2;
            }
            other if other.starts_with("--session=") => {
                session = Some(split_inline_value(other)?);
                index += 1;
            }
            "--model" => {
                model = Some(take_option_value(args, index, "--model")?);
                index += 2;
            }
            other if other.starts_with("--model=") => {
                model = Some(split_inline_value(other)?);
                index += 1;
            }
            "-e" | "--ext" | "--extension" => {
                let value = take_option_value(args, index, arg)?;
                explicit_extensions.push(PathBuf::from(value));
                index += 2;
            }
            other if other.starts_with("--ext=") || other.starts_with("--extension=") => {
                let value = split_inline_value(other)?;
                explicit_extensions.push(PathBuf::from(value));
                index += 1;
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
        model,
        explicit_extensions,
        quiet,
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
                version = Some(take_option_value(args, index, "--version")?);
                index += 2;
            }
            other if other.starts_with("--version=") => {
                version = Some(split_inline_value(other)?);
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
    let mut yes = false;
    let mut remove_data = false;
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::Uninstall)),
            "-y" | "--yes" => yes = true,
            "--remove-data" | "--purge" => remove_data = true,
            other if other.starts_with('-') => {
                return Err(CliParseError::UnknownOption(other.to_owned()));
            }
            other => return Err(CliParseError::UnexpectedArgument(other.to_owned())),
        }
    }
    Ok(CliCommand::Uninstall(UninstallOptions { yes, remove_data }))
}

fn parse_resume(
    args: &[String],
    mut explicit_extensions: Vec<PathBuf>,
    mut alt_screen: bool,
) -> Result<CliCommand, CliParseError> {
    let mut last = false;
    let mut session: Option<String> = None;
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::Resume)),
            "--no-alt-screen" => {
                alt_screen = false;
                index += 1;
            }
            "--last" => {
                if session.is_some() {
                    return Err(CliParseError::UnexpectedArgument(arg.to_owned()));
                }
                last = true;
                index += 1;
            }
            "-e" | "--ext" | "--extension" => {
                let value = take_option_value(args, index, arg)?;
                explicit_extensions.push(PathBuf::from(value));
                index += 2;
            }
            other if other.starts_with("--ext=") || other.starts_with("--extension=") => {
                let value = split_inline_value(other)?;
                explicit_extensions.push(PathBuf::from(value));
                index += 1;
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
        alt_screen,
        initial_prompt: None,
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
            Some("new") => Ok(CliCommand::Help(HelpTopic::ExtNew)),
            Some("copy") => Ok(CliCommand::Help(HelpTopic::ExtCopy)),
            Some("sync") => Ok(CliCommand::Help(HelpTopic::ExtSync)),
            Some("diff") => Ok(CliCommand::Help(HelpTopic::ExtDiff)),
            Some("revert") => Ok(CliCommand::Help(HelpTopic::ExtRevert)),
            Some(other) => Err(CliParseError::UnknownExtSubcommand(other.to_owned())),
        },
        "new" => parse_ext_new(&args[1..]),
        "copy" => parse_ext_copy(&args[1..]),
        "sync" => parse_ext_sync(&args[1..]),
        "diff" => parse_ext_diff(&args[1..]),
        "revert" => parse_ext_revert(&args[1..]),
        other => Err(CliParseError::UnknownExtSubcommand(other.to_owned())),
    }
}


fn parse_ext_new(args: &[String]) -> Result<CliCommand, CliParseError> {
    let mut scope = InstallScope::User;
    let mut name: Option<String> = None;
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::ExtNew)),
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
        return Err(CliParseError::MissingValue("ext new <name>".to_owned()));
    };
    Ok(CliCommand::ExtNew { name, scope })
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
                as_name = Some(take_option_value(args, index, "--as")?);
                index += 2;
            }
            other if other.starts_with("--as=") => {
                as_name = Some(split_inline_value(other)?);
                index += 1;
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
    let mut has_local_flag = false;
    let mut official = false;
    let mut name: Option<String> = None;
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::ExtSync)),
            "-l" | "--local" => {
                scope = InstallScope::Project;
                has_local_flag = true;
            }
            "--official" => official = true,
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
    if official && (has_local_flag || name.is_some()) {
        return Err(CliParseError::ConflictingOptions(
            "--official cannot be combined with --local or an extension name".to_owned(),
        ));
    }
    Ok(CliCommand::ExtSync {
        name,
        scope,
        official,
    })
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

fn take_option_value(args: &[String], index: usize, flag: &str) -> Result<String, CliParseError> {
    let Some(value) = args.get(index + 1) else {
        return Err(CliParseError::MissingValue(flag.to_owned()));
    };
    if value.starts_with('-') {
        return Err(CliParseError::MissingValue(flag.to_owned()));
    }
    Ok(value.clone())
}

fn split_inline_value(arg: &str) -> Result<String, CliParseError> {
    let Some((flag, value)) = arg.split_once('=') else {
        return Err(CliParseError::UnknownOption(arg.to_owned()));
    };
    if value.is_empty() {
        return Err(CliParseError::MissingValue(flag.to_owned()));
    }
    Ok(value.to_owned())
}
