use std::path::PathBuf;

use lh_core::InstallScope;
use rust_i18n::t;

use super::strings::{MISSING_VALUE, UNEXPECTED_ARG, UNKNOWN_OPTION, UNKNOWN_SUBCOMMAND};

use crate::exec::{ExecOptions, ExecOutputMode};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelpTopic {
    Main,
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliCommand {
    Tui {
        explicit_extensions: Vec<PathBuf>,
    },
    Help(HelpTopic),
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
        });
    };
    match first {
        "-h" | "--help" => Ok(CliCommand::Help(HelpTopic::Main)),
        "help" => parse_help(&args[1..]),
        "exec" => parse_exec(&args[1..]),
        "acp" => parse_acp(&args[1..]),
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
        "install" => Ok(CliCommand::Help(HelpTopic::Install)),
        "list" => Ok(CliCommand::Help(HelpTopic::List)),
        "remove" => Ok(CliCommand::Help(HelpTopic::Remove)),
        "exec" => Ok(CliCommand::Help(HelpTopic::Exec)),
        "acp" => Ok(CliCommand::Help(HelpTopic::Acp)),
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn vec_str(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn parses_top_level_verbs_and_ext_management_commands() {
        assert_eq!(
            parse_args(&vec_str(&["install", "git:github.com/user/repo@v1"])).unwrap(),
            CliCommand::Install {
                source: "git:github.com/user/repo@v1".to_owned(),
                scope: InstallScope::User,
            }
        );
        assert_eq!(
            parse_args(&vec_str(&["install", "./my-ext", "-l"])).unwrap(),
            CliCommand::Install {
                source: "./my-ext".to_owned(),
                scope: InstallScope::Project,
            }
        );
        assert_eq!(parse_args(&vec_str(&["list"])).unwrap(), CliCommand::List);
        assert_eq!(
            parse_args(&vec_str(&["remove", "my-ext", "--local"])).unwrap(),
            CliCommand::Remove {
                target: "my-ext".to_owned(),
                scope: InstallScope::Project,
            }
        );
        assert_eq!(
            parse_args(&vec_str(&["ext", "copy", "tavily"])).unwrap(),
            CliCommand::ExtCopy {
                name: "tavily".to_owned(),
                scope: InstallScope::User,
                as_name: None,
            }
        );
        assert_eq!(
            parse_args(&vec_str(&["ext", "copy", "tavily", "--as", "my-tavily", "-l"])).unwrap(),
            CliCommand::ExtCopy {
                name: "tavily".to_owned(),
                scope: InstallScope::Project,
                as_name: Some("my-tavily".to_owned()),
            }
        );
        assert_eq!(
            parse_args(&vec_str(&["ext", "sync"])).unwrap(),
            CliCommand::ExtSync {
                name: None,
                scope: InstallScope::User,
            }
        );
        assert_eq!(
            parse_args(&vec_str(&["ext", "sync", "tavily", "-l"])).unwrap(),
            CliCommand::ExtSync {
                name: Some("tavily".to_owned()),
                scope: InstallScope::Project,
            }
        );
        assert_eq!(
            parse_args(&vec_str(&["ext", "diff", "tavily"])).unwrap(),
            CliCommand::ExtDiff {
                name: "tavily".to_owned(),
                scope: InstallScope::User,
            }
        );
        assert_eq!(
            parse_args(&vec_str(&["ext", "revert", "tavily", "-l"])).unwrap(),
            CliCommand::ExtRevert {
                name: "tavily".to_owned(),
                scope: InstallScope::Project,
            }
        );
    }

    #[test]
    fn parses_per_command_help_flags() {
        assert_eq!(
            parse_args(&vec_str(&["--help"])).unwrap(),
            CliCommand::Help(HelpTopic::Main)
        );
        assert_eq!(
            parse_args(&vec_str(&["install", "-h"])).unwrap(),
            CliCommand::Help(HelpTopic::Install)
        );
        assert_eq!(
            parse_args(&vec_str(&["list", "--help"])).unwrap(),
            CliCommand::Help(HelpTopic::List)
        );
        assert_eq!(
            parse_args(&vec_str(&["remove", "-h"])).unwrap(),
            CliCommand::Help(HelpTopic::Remove)
        );
        assert_eq!(
            parse_args(&vec_str(&["exec", "--help"])).unwrap(),
            CliCommand::Help(HelpTopic::Exec)
        );
        assert_eq!(
            parse_args(&vec_str(&["ext", "-h"])).unwrap(),
            CliCommand::Help(HelpTopic::Ext)
        );
        assert_eq!(
            parse_args(&vec_str(&["ext", "copy", "-h"])).unwrap(),
            CliCommand::Help(HelpTopic::ExtCopy)
        );
        assert_eq!(
            parse_args(&vec_str(&["ext", "sync", "--help"])).unwrap(),
            CliCommand::Help(HelpTopic::ExtSync)
        );
        assert_eq!(
            parse_args(&vec_str(&["ext", "diff", "-h"])).unwrap(),
            CliCommand::Help(HelpTopic::ExtDiff)
        );
        assert_eq!(
            parse_args(&vec_str(&["ext", "revert", "-h"])).unwrap(),
            CliCommand::Help(HelpTopic::ExtRevert)
        );
    }

    #[test]
    fn parses_repeatable_explicit_extension_flags_for_tui() {
        assert_eq!(
            parse_args(&vec_str(&["-e", "./one", "--ext", "./two"])).unwrap(),
            CliCommand::Tui {
                explicit_extensions: vec![PathBuf::from("./one"), PathBuf::from("./two")],
            }
        );
    }

    #[test]
    fn rejects_missing_values_unknown_options_and_removed_subcommands() {
        assert!(matches!(
            parse_args(&vec_str(&["install"])),
            Err(CliParseError::MissingValue(_))
        ));
        assert!(matches!(
            parse_args(&vec_str(&["remove", "--bogus", "x"])),
            Err(CliParseError::UnknownOption(_))
        ));
        assert!(matches!(
            parse_args(&vec_str(&["ext", "new", "./x"])),
            Err(CliParseError::UnknownExtSubcommand(_))
        ));
        assert!(matches!(
            parse_args(&vec_str(&["ext", "check", "./x"])),
            Err(CliParseError::UnknownExtSubcommand(_))
        ));
    }
}
