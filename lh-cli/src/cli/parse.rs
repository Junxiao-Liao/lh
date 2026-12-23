use clap::{
    Parser,
    error::{ContextKind, ContextValue, ErrorKind},
};

use super::{
    args::Cli,
    help::error_help_topic,
    types::{CliCommand, CliParseError},
};

pub fn parse_args(args: &[String]) -> Result<CliCommand, CliParseError> {
    let argv = std::iter::once("lh").chain(args.iter().map(String::as_str));
    match Cli::try_parse_from(argv) {
        Ok(cli) => cli.into_command(),
        Err(error) => map_clap_error(error, args),
    }
}

fn map_clap_error(error: clap::Error, args: &[String]) -> Result<CliCommand, CliParseError> {
    match error.kind() {
        ErrorKind::DisplayHelp | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => {
            Ok(CliCommand::Help(error_help_topic(args)))
        }
        ErrorKind::DisplayVersion => Ok(CliCommand::Version),
        ErrorKind::UnknownArgument => {
            let arg = context_string(&error, ContextKind::InvalidArg)
                .unwrap_or_else(|| error.to_string());
            if arg.starts_with('-') {
                Err(CliParseError::UnknownOption(arg))
            } else {
                Err(CliParseError::UnexpectedArgument(arg))
            }
        }
        ErrorKind::InvalidSubcommand => {
            let name = context_string(&error, ContextKind::InvalidSubcommand)
                .unwrap_or_else(|| error.to_string());
            if args.iter().any(|arg| arg == "ext") {
                Err(CliParseError::UnknownExtSubcommand(name))
            } else {
                Err(CliParseError::UnknownSubcommand(name))
            }
        }
        ErrorKind::MissingRequiredArgument | ErrorKind::MissingSubcommand => {
            let item = context_string(&error, ContextKind::InvalidArg)
                .unwrap_or_else(|| error.to_string());
            Err(CliParseError::MissingValue(item))
        }
        ErrorKind::ArgumentConflict => Err(CliParseError::ConflictingOptions(error.to_string())),
        ErrorKind::InvalidValue | ErrorKind::ValueValidation | ErrorKind::TooFewValues => {
            let item = context_string(&error, ContextKind::InvalidArg)
                .or_else(|| context_string(&error, ContextKind::InvalidValue))
                .unwrap_or_else(|| error.to_string());
            if error.kind() == ErrorKind::TooFewValues {
                Err(CliParseError::MissingValue(item))
            } else {
                Err(CliParseError::UnexpectedArgument(item))
            }
        }
        _ => Err(CliParseError::UnexpectedArgument(error.to_string())),
    }
}

fn context_string(error: &clap::Error, kind: ContextKind) -> Option<String> {
    match error.get(kind)? {
        ContextValue::String(value) => Some(value.clone()),
        ContextValue::Strings(values) => values.first().cloned(),
        _ => None,
    }
}
