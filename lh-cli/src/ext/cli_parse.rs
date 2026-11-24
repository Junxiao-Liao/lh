use std::path::PathBuf;

use lh_core::InstallScope;
use rust_i18n::t;

use super::strings::{MISSING_VALUE, UNEXPECTED_ARG, UNKNOWN_OPTION, UNKNOWN_SUBCOMMAND};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliCommand {
    Tui {
        explicit_extensions: Vec<PathBuf>,
    },
    Help,
    ExtHelp,
    Exec,
    ExtNew {
        directory: PathBuf,
        name: Option<String>,
    },
    Install {
        source: String,
        scope: InstallScope,
    },
    List,
    Remove {
        target: String,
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
        "-h" | "--help" | "help" => Ok(CliCommand::Help),
        "exec" => Ok(CliCommand::Exec),
        "install" => parse_install(&args[1..]),
        "list" => parse_list(&args[1..]),
        "remove" => parse_remove(&args[1..]),
        "ext" => parse_ext(&args[1..]),
        option if option.starts_with('-') => parse_tui_flags(args),
        other => Err(CliParseError::UnknownSubcommand(other.to_owned())),
    }
}

fn parse_tui_flags(args: &[String]) -> Result<CliCommand, CliParseError> {
    let mut explicit_extensions = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "-h" | "--help" => return Ok(CliCommand::Help),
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
            "-h" | "--help" => return Ok(CliCommand::ExtHelp),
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
            "-h" | "--help" => Ok(CliCommand::ExtHelp),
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
            "-h" | "--help" => return Ok(CliCommand::ExtHelp),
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
        return Ok(CliCommand::ExtHelp);
    };
    match sub {
        "-h" | "--help" | "help" => Ok(CliCommand::ExtHelp),
        "new" => parse_ext_new(&args[1..]),
        other => Err(CliParseError::UnknownExtSubcommand(other.to_owned())),
    }
}

fn parse_ext_new(args: &[String]) -> Result<CliCommand, CliParseError> {
    let mut directory: Option<PathBuf> = None;
    let mut name: Option<String> = None;
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "-h" | "--help" => return Ok(CliCommand::ExtHelp),
            "--name" => {
                let Some(value) = args.get(index + 1) else {
                    return Err(CliParseError::MissingValue("--name".to_owned()));
                };
                if value.starts_with('-') {
                    return Err(CliParseError::MissingValue("--name".to_owned()));
                }
                name = Some(value.clone());
                index += 2;
            }
            other if other.starts_with('-') => {
                return Err(CliParseError::UnknownOption(other.to_owned()));
            }
            other => {
                if directory.is_some() {
                    return Err(CliParseError::UnexpectedArgument(other.to_owned()));
                }
                directory = Some(PathBuf::from(other));
                index += 1;
            }
        }
    }
    let Some(directory) = directory else {
        return Err(CliParseError::MissingValue("ext new <path>".to_owned()));
    };
    Ok(CliCommand::ExtNew { directory, name })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn vec_str(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn parses_top_level_pi_verbs_and_ext_new() {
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
            parse_args(&vec_str(&["ext", "new", "./hello", "--name", "greeter"])).unwrap(),
            CliCommand::ExtNew {
                directory: PathBuf::from("./hello"),
                name: Some("greeter".to_owned()),
            }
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
    fn rejects_missing_values_and_unknown_options() {
        assert!(matches!(
            parse_args(&vec_str(&["install"])),
            Err(CliParseError::MissingValue(_))
        ));
        assert!(matches!(
            parse_args(&vec_str(&["remove", "--bogus", "x"])),
            Err(CliParseError::UnknownOption(_))
        ));
        assert!(matches!(
            parse_args(&vec_str(&["ext", "check", "./x"])),
            Err(CliParseError::UnknownExtSubcommand(_))
        ));
    }
}
