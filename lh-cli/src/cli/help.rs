use rust_i18n::t;

use crate::ext::strings::{
    CONFIG_USAGE, COPY_USAGE, DIFF_USAGE, DISABLE_USAGE, ENABLE_USAGE, INSPECT_USAGE,
    INSTALL_USAGE, LIST_USAGE, MCP_USAGE, NEW_USAGE, REMOVE_USAGE, REVERT_USAGE, SYNC_USAGE, USAGE,
    VERIFY_USAGE,
};

use super::types::{CliParseError, HelpTopic};

pub fn format_help(topic: HelpTopic) -> String {
    let key = match topic {
        HelpTopic::Main => crate::strings::USAGE,
        HelpTopic::Help => crate::strings::HELP_USAGE,
        HelpTopic::Resume => crate::strings::RESUME_USAGE,
        HelpTopic::Login => crate::strings::LOGIN_USAGE,
        HelpTopic::Install => INSTALL_USAGE,
        HelpTopic::List => return list_help("lh list", "lh ext list"),
        HelpTopic::Remove => REMOVE_USAGE,
        HelpTopic::Ext => USAGE,
        HelpTopic::ExtList => return list_help("lh ext list", "lh list"),
        HelpTopic::ExtEnable => ENABLE_USAGE,
        HelpTopic::ExtDisable => DISABLE_USAGE,
        HelpTopic::ExtConfig => CONFIG_USAGE,
        HelpTopic::ExtMcp => MCP_USAGE,
        HelpTopic::ExtNew => NEW_USAGE,
        HelpTopic::ExtCopy => COPY_USAGE,
        HelpTopic::ExtSync => SYNC_USAGE,
        HelpTopic::ExtDiff => DIFF_USAGE,
        HelpTopic::ExtRevert => REVERT_USAGE,
        HelpTopic::ExtVerify => VERIFY_USAGE,
        HelpTopic::ExtInspect => INSPECT_USAGE,
        HelpTopic::Exec => crate::strings::EXEC_USAGE,
        HelpTopic::Acp => crate::strings::ACP_USAGE,
        HelpTopic::Sandbox => crate::strings::SANDBOX_USAGE,
        HelpTopic::SandboxSetup => crate::strings::SANDBOX_SETUP_USAGE,
        HelpTopic::Storage => crate::strings::STORAGE_USAGE,
        HelpTopic::StorageStatus => crate::strings::STORAGE_STATUS_USAGE,
        HelpTopic::StoragePrune => crate::strings::STORAGE_PRUNE_USAGE,
        HelpTopic::StorageReports => crate::strings::STORAGE_REPORTS_USAGE,
        HelpTopic::Update => crate::update::strings::UPDATE_USAGE,
        HelpTopic::Uninstall => crate::update::strings::UNINSTALL_USAGE,
    };
    t!(key).to_string()
}

pub fn format_usage_error(error: &CliParseError, args: &[String]) -> String {
    let help = format_help(error_help_topic(args));
    let usage: String = help
        .lines()
        .skip_while(|line| *line != t!(crate::strings::USAGE_HEADING))
        .take_while(|line| !line.is_empty())
        .flat_map(|line| [line, "\n"])
        .collect();
    let more = t!(crate::strings::USAGE_MORE);
    format!("lh: {error}\n\n{usage}\n{more}")
}

fn list_help(command: &str, same_command: &str) -> String {
    t!(LIST_USAGE, command = command, same_command = same_command).to_string()
}

pub(super) fn error_help_topic(args: &[String]) -> HelpTopic {
    for arg in args {
        match arg.as_str() {
            "help" => return HelpTopic::Help,
            "resume" => return HelpTopic::Resume,
            "login" => return HelpTopic::Login,
            "install" => return HelpTopic::Install,
            "list" => return HelpTopic::List,
            "remove" => return HelpTopic::Remove,
            "exec" => return HelpTopic::Exec,
            "acp" => return HelpTopic::Acp,
            "sandbox" => {
                if let Some(pos) = args.iter().position(|item| item == "sandbox") {
                    return match args.get(pos + 1).map(String::as_str) {
                        Some("setup") => HelpTopic::SandboxSetup,
                        _ => HelpTopic::Sandbox,
                    };
                }
                return HelpTopic::Sandbox;
            }
            "storage" => {
                if let Some(pos) = args.iter().position(|item| item == "storage") {
                    return match args.get(pos + 1).map(String::as_str) {
                        Some("status") => HelpTopic::StorageStatus,
                        Some("prune") => HelpTopic::StoragePrune,
                        Some("reports") => HelpTopic::StorageReports,
                        _ => HelpTopic::Storage,
                    };
                }
                return HelpTopic::Storage;
            }
            "update" => return HelpTopic::Update,
            "uninstall" => return HelpTopic::Uninstall,
            "ext" => {
                if let Some(pos) = args.iter().position(|item| item == "ext") {
                    return match args.get(pos + 1).map(String::as_str) {
                        Some("list") => HelpTopic::ExtList,
                        Some("enable") => HelpTopic::ExtEnable,
                        Some("disable") => HelpTopic::ExtDisable,
                        Some("config") => HelpTopic::ExtConfig,
                        Some("mcp") => HelpTopic::ExtMcp,
                        Some("new") => HelpTopic::ExtNew,
                        Some("copy") => HelpTopic::ExtCopy,
                        Some("sync") => HelpTopic::ExtSync,
                        Some("diff") => HelpTopic::ExtDiff,
                        Some("revert") => HelpTopic::ExtRevert,
                        Some("verify") => HelpTopic::ExtVerify,
                        Some("inspect") => HelpTopic::ExtInspect,
                        _ => HelpTopic::Ext,
                    };
                }
                return HelpTopic::Ext;
            }
            _ => {}
        }
    }
    HelpTopic::Main
}
