use std::path::PathBuf;

use lh_core::api::extensions::InstallScope;
use rust_i18n::t;

use crate::{
    exec::ExecOptions,
    ext::strings::{MISSING_VALUE, UNEXPECTED_ARG, UNKNOWN_OPTION, UNKNOWN_SUBCOMMAND},
    update::{UninstallOptions, UpdateOptions},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelpTopic {
    Main,
    Help,
    Resume,
    Login,
    Install,
    List,
    Remove,
    Ext,
    ExtList,
    ExtEnable,
    ExtDisable,
    ExtConfig,
    ExtMcp,
    ExtNew,
    ExtCopy,
    ExtSync,
    ExtDiff,
    ExtRevert,
    ExtVerify,
    ExtInspect,
    Exec,
    Acp,
    Sandbox,
    SandboxSetup,
    Storage,
    StorageStatus,
    StoragePrune,
    StorageReports,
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
    Login {
        provider: Option<String>,
    },
    Update(UpdateOptions),
    Uninstall(UninstallOptions),
    Exec(ExecOptions),
    Acp,
    SandboxSetup {
        image: Option<String>,
    },
    StorageStatus {
        all_projects: bool,
    },
    StoragePrune {
        caches: bool,
        deep_research: bool,
        all_projects: bool,
        dry_run: bool,
    },
    StorageReports {
        run_id: Option<String>,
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
    ExtList,
    ExtEnable {
        name: String,
        scope: lh_core::api::config::WriteScope,
        sets: Vec<(String, String)>,
    },
    ExtDisable {
        name: String,
        scope: lh_core::api::config::WriteScope,
    },
    ExtConfig {
        name: String,
        scope: lh_core::api::config::WriteScope,
        sets: Vec<(String, String)>,
        unsets: Vec<String>,
    },
    ExtMcp(crate::ext::McpSubcommand),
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
    ExtVerify {
        target: String,
        scope: InstallScope,
    },
    ExtInspect {
        name: String,
        scope: Option<InstallScope>,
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
    InvalidValue {
        option: &'static str,
        reason: String,
    },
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
            Self::UnknownOption(option) => t!(UNKNOWN_OPTION, option = option.as_str()).to_string(),
            Self::MissingValue(item) => t!(MISSING_VALUE, item = item.as_str()).to_string(),
            Self::UnexpectedArgument(arg) => t!(UNEXPECTED_ARG, arg = arg.as_str()).to_string(),
            Self::ConflictingOptions(detail) => detail.clone(),
            Self::InvalidValue { option, reason } => format!("{option}: {reason}"),
        };
        formatter.write_str(&text)
    }
}

impl std::error::Error for CliParseError {}
