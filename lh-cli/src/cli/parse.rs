use std::path::PathBuf;

use lh_core::api::extensions::InstallScope;

use crate::{
    exec::{ExecOptions, ExecOutputMode},
    update::{UninstallOptions, UpdateOptions},
};

use super::types::{CliCommand, CliParseError, HelpTopic, ResumeTarget};

pub fn parse_args(args: &[String]) -> Result<CliCommand, CliParseError> {
    let mut explicit_extensions = Vec::new();
    let mut alt_screen = true;
    let mut index = 0usize;

    while index < args.len() {
        let arg = args[index].as_str();
        if let Some(advance) = try_parse_extension_flag(args, index, &mut explicit_extensions)? {
            index += advance;
            continue;
        }
        match arg {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::Main)),
            "-V" | "--version" => return Ok(CliCommand::Version),
            "--no-alt-screen" => {
                alt_screen = false;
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
                    "login" => parse_login(rest),
                    "exec" => parse_exec(rest, explicit_extensions),
                    "acp" => parse_acp(rest),
                    "sandbox" => parse_sandbox(rest),
                    "update" => parse_update(rest),
                    "uninstall" => parse_uninstall(rest),
                    "install" => parse_install(rest),
                    "list" => parse_list(rest),
                    "remove" => parse_remove(rest),
                    "ext" => parse_ext(rest),
                    prompt => parse_tui_tail(
                        rest,
                        explicit_extensions,
                        alt_screen,
                        Some(prompt.to_owned()),
                    ),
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
        if let Some(advance) = try_parse_extension_flag(args, index, &mut explicit_extensions)? {
            index += advance;
            continue;
        }
        match arg {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::Main)),
            "--no-alt-screen" => {
                alt_screen = false;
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
        "login" => Ok(CliCommand::Help(HelpTopic::Login)),
        "install" => Ok(CliCommand::Help(HelpTopic::Install)),
        "list" => Ok(CliCommand::Help(HelpTopic::List)),
        "remove" => Ok(CliCommand::Help(HelpTopic::Remove)),
        "exec" => Ok(CliCommand::Help(HelpTopic::Exec)),
        "acp" => Ok(CliCommand::Help(HelpTopic::Acp)),
        "sandbox" => match args.get(1).map(String::as_str) {
            None => Ok(CliCommand::Help(HelpTopic::Sandbox)),
            Some("setup") => Ok(CliCommand::Help(HelpTopic::SandboxSetup)),
            Some(other) => Err(CliParseError::UnknownSubcommand(other.to_owned())),
        },
        "update" => Ok(CliCommand::Help(HelpTopic::Update)),
        "uninstall" => Ok(CliCommand::Help(HelpTopic::Uninstall)),
        "ext" => match args.get(1).map(String::as_str) {
            None => Ok(CliCommand::Help(HelpTopic::Ext)),
            Some("list") => Ok(CliCommand::Help(HelpTopic::ExtList)),
            Some("enable") => Ok(CliCommand::Help(HelpTopic::ExtEnable)),
            Some("disable") => Ok(CliCommand::Help(HelpTopic::ExtDisable)),
            Some("config") => Ok(CliCommand::Help(HelpTopic::ExtConfig)),
            Some("mcp") => Ok(CliCommand::Help(HelpTopic::ExtMcp)),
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

fn parse_login(args: &[String]) -> Result<CliCommand, CliParseError> {
    let mut provider = None;
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::Login)),
            other if other.starts_with('-') => {
                return Err(CliParseError::UnknownOption(other.to_owned()));
            }
            other => {
                if provider.is_some() {
                    return Err(CliParseError::UnexpectedArgument(other.to_owned()));
                }
                provider = Some(other.to_owned());
            }
        }
    }
    Ok(CliCommand::Login { provider })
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
        if let Some(advance) = try_parse_extension_flag(args, index, &mut explicit_extensions)? {
            index += advance;
            continue;
        }
        match arg {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::Exec)),
            "--json" => {
                if saw_jsonl {
                    return Err(CliParseError::ConflictingOptions(
                        rust_i18n::t!("cli.conflict_json_modes").to_string(),
                    ));
                }
                saw_json = true;
                output = ExecOutputMode::Json;
                index += 1;
            }
            "--jsonl" => {
                if saw_json {
                    return Err(CliParseError::ConflictingOptions(
                        rust_i18n::t!("cli.conflict_json_modes").to_string(),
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
    let mut login = false;
    let mut provider = None;
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::Acp)),
            "--login" => login = true,
            other if other.starts_with('-') => {
                return Err(CliParseError::UnknownOption(other.to_owned()));
            }
            other if login && provider.is_none() => {
                provider = Some(other.to_owned());
            }
            other => return Err(CliParseError::UnexpectedArgument(other.to_owned())),
        }
    }
    if login {
        Ok(CliCommand::Login { provider })
    } else {
        Ok(CliCommand::Acp)
    }
}

fn parse_sandbox(args: &[String]) -> Result<CliCommand, CliParseError> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Ok(CliCommand::Help(HelpTopic::Sandbox));
    };
    match sub {
        "-h" | "--help" => Ok(CliCommand::Help(HelpTopic::Sandbox)),
        "help" => match args.get(1).map(String::as_str) {
            None => Ok(CliCommand::Help(HelpTopic::Sandbox)),
            Some("setup") => Ok(CliCommand::Help(HelpTopic::SandboxSetup)),
            Some(other) => Err(CliParseError::UnknownSubcommand(other.to_owned())),
        },
        "setup" => parse_sandbox_setup(&args[1..]),
        other if other.starts_with('-') => Err(CliParseError::UnknownOption(other.to_owned())),
        other => Err(CliParseError::UnknownSubcommand(other.to_owned())),
    }
}

fn parse_sandbox_setup(args: &[String]) -> Result<CliCommand, CliParseError> {
    let mut image: Option<String> = None;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::SandboxSetup)),
            "--image" => {
                image = Some(take_option_value(args, index, "--image")?);
                index += 2;
            }
            other if other.starts_with("--image=") => {
                image = Some(split_inline_value(other)?);
                index += 1;
            }
            other if other.starts_with('-') => {
                return Err(CliParseError::UnknownOption(other.to_owned()));
            }
            other => return Err(CliParseError::UnexpectedArgument(other.to_owned())),
        }
    }
    Ok(CliCommand::SandboxSetup { image })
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
        if let Some(advance) = try_parse_extension_flag(args, index, &mut explicit_extensions)? {
            index += advance;
            continue;
        }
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
    match parse_scoped_single_arg(
        args,
        HelpTopic::Install,
        rust_i18n::t!("cli.usage_install").as_ref(),
    )? {
        ScopedArg::Help(topic) => Ok(CliCommand::Help(topic)),
        ScopedArg::Value { value, scope } => Ok(CliCommand::Install {
            source: value,
            scope,
        }),
    }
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
    match parse_scoped_single_arg(
        args,
        HelpTopic::Remove,
        rust_i18n::t!("cli.usage_remove").as_ref(),
    )? {
        ScopedArg::Help(topic) => Ok(CliCommand::Help(topic)),
        ScopedArg::Value { value, scope } => Ok(CliCommand::Remove {
            target: value,
            scope,
        }),
    }
}

fn parse_ext(args: &[String]) -> Result<CliCommand, CliParseError> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Ok(CliCommand::Help(HelpTopic::Ext));
    };
    match sub {
        "-h" | "--help" => Ok(CliCommand::Help(HelpTopic::Ext)),
        "help" => match args.get(1).map(String::as_str) {
            None => Ok(CliCommand::Help(HelpTopic::Ext)),
            Some("list") => Ok(CliCommand::Help(HelpTopic::ExtList)),
            Some("enable") => Ok(CliCommand::Help(HelpTopic::ExtEnable)),
            Some("disable") => Ok(CliCommand::Help(HelpTopic::ExtDisable)),
            Some("config") => Ok(CliCommand::Help(HelpTopic::ExtConfig)),
            Some("mcp") => Ok(CliCommand::Help(HelpTopic::ExtMcp)),
            Some("new") => Ok(CliCommand::Help(HelpTopic::ExtNew)),
            Some("copy") => Ok(CliCommand::Help(HelpTopic::ExtCopy)),
            Some("sync") => Ok(CliCommand::Help(HelpTopic::ExtSync)),
            Some("diff") => Ok(CliCommand::Help(HelpTopic::ExtDiff)),
            Some("revert") => Ok(CliCommand::Help(HelpTopic::ExtRevert)),
            Some("verify") => Ok(CliCommand::Help(HelpTopic::ExtVerify)),
            Some("inspect") => Ok(CliCommand::Help(HelpTopic::ExtInspect)),
            Some(other) => Err(CliParseError::UnknownExtSubcommand(other.to_owned())),
        },
        "list" => match args.get(1).map(String::as_str) {
            None => Ok(CliCommand::ExtList),
            Some("-h" | "--help") => Ok(CliCommand::Help(HelpTopic::ExtList)),
            Some(other) if other.starts_with('-') => {
                Err(CliParseError::UnknownOption(other.to_owned()))
            }
            Some(other) => Err(CliParseError::UnexpectedArgument(other.to_owned())),
        },
        "enable" => parse_ext_enable(&args[1..]),
        "disable" => parse_ext_disable(&args[1..]),
        "config" => parse_ext_config(&args[1..]),
        "mcp" => parse_ext_mcp(&args[1..]),
        "new" => match parse_scoped_single_arg(
            &args[1..],
            HelpTopic::ExtNew,
            rust_i18n::t!("cli.usage_ext_new").as_ref(),
        )? {
            ScopedArg::Help(topic) => Ok(CliCommand::Help(topic)),
            ScopedArg::Value { value, scope } => Ok(CliCommand::ExtNew { name: value, scope }),
        },
        "copy" => parse_ext_copy(&args[1..]),
        "sync" => parse_ext_sync(&args[1..]),
        "diff" => {
            match parse_scoped_single_arg(
                &args[1..],
                HelpTopic::ExtDiff,
                rust_i18n::t!("cli.usage_ext_diff").as_ref(),
            )? {
                ScopedArg::Help(topic) => Ok(CliCommand::Help(topic)),
                ScopedArg::Value { value, scope } => Ok(CliCommand::ExtDiff { name: value, scope }),
            }
        }
        "revert" => {
            match parse_scoped_single_arg(
                &args[1..],
                HelpTopic::ExtRevert,
                rust_i18n::t!("cli.usage_ext_revert").as_ref(),
            )? {
                ScopedArg::Help(topic) => Ok(CliCommand::Help(topic)),
                ScopedArg::Value { value, scope } => {
                    Ok(CliCommand::ExtRevert { name: value, scope })
                }
            }
        }
        "verify" => {
            match parse_scoped_single_arg(
                &args[1..],
                HelpTopic::ExtVerify,
                rust_i18n::t!("cli.usage_ext_verify").as_ref(),
            )? {
                ScopedArg::Help(topic) => Ok(CliCommand::Help(topic)),
                ScopedArg::Value { value, scope } => Ok(CliCommand::ExtVerify {
                    target: value,
                    scope,
                }),
            }
        }
        "inspect" => {
            match parse_scoped_single_arg(
                &args[1..],
                HelpTopic::ExtInspect,
                rust_i18n::t!("cli.usage_ext_inspect").as_ref(),
            )? {
                ScopedArg::Help(topic) => Ok(CliCommand::Help(topic)),
                ScopedArg::Value { value, scope } => {
                    Ok(CliCommand::ExtInspect { name: value, scope })
                }
            }
        }
        other => Err(CliParseError::UnknownExtSubcommand(other.to_owned())),
    }
}

fn parse_ext_enable(args: &[String]) -> Result<CliCommand, CliParseError> {
    let mut scope = lh_core::api::config::WriteScope::Global;
    let mut name: Option<String> = None;
    let mut sets = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::ExtEnable)),
            "--project" | "-l" | "--local" => {
                scope = lh_core::api::config::WriteScope::Project;
                index += 1;
            }
            "--global" => {
                scope = lh_core::api::config::WriteScope::Global;
                index += 1;
            }
            "--set" => {
                let raw = take_option_value(args, index, "--set")?;
                sets.push(parse_key_value_assignment(&raw)?);
                index += 2;
            }
            other if other.starts_with("--set=") => {
                let raw = split_inline_value(other)?;
                sets.push(parse_key_value_assignment(&raw)?);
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
        return Err(CliParseError::MissingValue(
            rust_i18n::t!("cli.usage_ext_enable").to_string(),
        ));
    };
    Ok(CliCommand::ExtEnable { name, scope, sets })
}

fn parse_ext_disable(args: &[String]) -> Result<CliCommand, CliParseError> {
    let mut scope = lh_core::api::config::WriteScope::Global;
    let mut name: Option<String> = None;
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::ExtDisable)),
            "--project" | "-l" | "--local" => scope = lh_core::api::config::WriteScope::Project,
            "--global" => scope = lh_core::api::config::WriteScope::Global,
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
        return Err(CliParseError::MissingValue(
            rust_i18n::t!("cli.usage_ext_disable").to_string(),
        ));
    };
    Ok(CliCommand::ExtDisable { name, scope })
}

fn parse_ext_config(args: &[String]) -> Result<CliCommand, CliParseError> {
    let mut scope = lh_core::api::config::WriteScope::Global;
    let mut name: Option<String> = None;
    let mut sets = Vec::new();
    let mut unsets = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::ExtConfig)),
            "--project" | "-l" | "--local" => {
                scope = lh_core::api::config::WriteScope::Project;
                index += 1;
            }
            "--global" => {
                scope = lh_core::api::config::WriteScope::Global;
                index += 1;
            }
            "--set" => {
                let raw = take_option_value(args, index, "--set")?;
                sets.push(parse_key_value_assignment(&raw)?);
                index += 2;
            }
            other if other.starts_with("--set=") => {
                let raw = split_inline_value(other)?;
                sets.push(parse_key_value_assignment(&raw)?);
                index += 1;
            }
            "--unset" => {
                unsets.push(take_option_value(args, index, "--unset")?);
                index += 2;
            }
            other if other.starts_with("--unset=") => {
                unsets.push(split_inline_value(other)?);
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
        return Err(CliParseError::MissingValue(
            rust_i18n::t!("cli.usage_ext_config").to_string(),
        ));
    };
    Ok(CliCommand::ExtConfig {
        name,
        scope,
        sets,
        unsets,
    })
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

fn parse_ext_mcp(args: &[String]) -> Result<CliCommand, CliParseError> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Ok(CliCommand::Help(HelpTopic::ExtMcp));
    };
    match sub {
        "-h" | "--help" => Ok(CliCommand::Help(HelpTopic::ExtMcp)),
        "list" => match args.get(1).map(String::as_str) {
            None => Ok(CliCommand::ExtMcp(crate::ext::McpSubcommand::List)),
            Some("-h" | "--help") => Ok(CliCommand::Help(HelpTopic::ExtMcp)),
            Some(other) if other.starts_with('-') => {
                Err(CliParseError::UnknownOption(other.to_owned()))
            }
            Some(other) => Err(CliParseError::UnexpectedArgument(other.to_owned())),
        },
        "add" => parse_ext_mcp_add(&args[1..]),
        "remove" | "rm" => parse_ext_mcp_named(&args[1..], |name, scope| {
            crate::ext::McpSubcommand::Remove { name, scope }
        }),
        "enable" => parse_ext_mcp_named(&args[1..], |name, scope| {
            crate::ext::McpSubcommand::Enable { name, scope }
        }),
        "disable" => parse_ext_mcp_named(&args[1..], |name, scope| {
            crate::ext::McpSubcommand::Disable { name, scope }
        }),
        "import" => parse_ext_mcp_named(&args[1..], |path, scope| {
            crate::ext::McpSubcommand::Import { path, scope }
        }),
        other => Err(CliParseError::UnknownExtSubcommand(other.to_owned())),
    }
}

fn parse_ext_mcp_named(
    args: &[String],
    build: impl FnOnce(String, lh_core::api::config::WriteScope) -> crate::ext::McpSubcommand,
) -> Result<CliCommand, CliParseError> {
    let mut scope = lh_core::api::config::WriteScope::Global;
    let mut target: Option<String> = None;
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::ExtMcp)),
            "--project" | "-l" | "--local" => scope = lh_core::api::config::WriteScope::Project,
            "--global" => scope = lh_core::api::config::WriteScope::Global,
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
            rust_i18n::t!("cli.usage_ext_mcp").to_string(),
        ));
    };
    Ok(CliCommand::ExtMcp(build(target, scope)))
}

fn parse_ext_mcp_add(args: &[String]) -> Result<CliCommand, CliParseError> {
    let mut name: Option<String> = None;
    let mut scope = lh_core::api::config::WriteScope::Global;
    let mut transport: Option<lh_core::api::mcp::McpTransportKind> = None;
    let mut command: Option<String> = None;
    let mut cmd_args: Vec<String> = Vec::new();
    let mut env = std::collections::BTreeMap::new();
    let mut cwd: Option<String> = None;
    let mut url: Option<String> = None;
    let mut headers = std::collections::BTreeMap::new();
    let mut enabled = true;
    let mut idle_timeout_secs = lh_core::api::mcp::DEFAULT_IDLE_TIMEOUT_SECS;
    let mut description: Option<String> = None;
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "-h" | "--help" => return Ok(CliCommand::Help(HelpTopic::ExtMcp)),
            "--project" | "-l" | "--local" => {
                scope = lh_core::api::config::WriteScope::Project;
                index += 1;
            }
            "--global" => {
                scope = lh_core::api::config::WriteScope::Global;
                index += 1;
            }
            "--disabled" => {
                enabled = false;
                index += 1;
            }
            "--transport" => {
                let raw = take_option_value(args, index, "--transport")?;
                transport = Some(lh_core::api::mcp::McpTransportKind::parse(&raw).ok_or_else(|| {
                    CliParseError::UnexpectedArgument(raw.clone())
                })?);
                index += 2;
            }
            "--command" => {
                command = Some(take_option_value(args, index, "--command")?);
                index += 2;
            }
            "--arg" => {
                cmd_args.push(take_option_value(args, index, "--arg")?);
                index += 2;
            }
            "--env" => {
                let raw = take_option_value(args, index, "--env")?;
                let (key, value) = parse_key_value_assignment(&raw)?;
                env.insert(key, value);
                index += 2;
            }
            "--cwd" => {
                cwd = Some(take_option_value(args, index, "--cwd")?);
                index += 2;
            }
            "--url" => {
                url = Some(take_option_value(args, index, "--url")?);
                index += 2;
            }
            "--header" => {
                let raw = take_option_value(args, index, "--header")?;
                let (key, value) = parse_key_value_assignment(&raw)?;
                headers.insert(key, value);
                index += 2;
            }
            "--idle-timeout" => {
                let raw = take_option_value(args, index, "--idle-timeout")?;
                idle_timeout_secs = raw
                    .trim()
                    .parse::<u64>()
                    .map_err(|_| CliParseError::UnexpectedArgument(raw))?;
                index += 2;
            }
            "--description" => {
                description = Some(take_option_value(args, index, "--description")?);
                index += 2;
            }
            "--" => {
                let rest = &args[index + 1..];
                if let Some((first, tail)) = rest.split_first() {
                    command = Some(first.clone());
                    cmd_args.extend(tail.iter().cloned());
                }
                break;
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
        return Err(CliParseError::MissingValue(
            rust_i18n::t!("cli.usage_ext_mcp").to_string(),
        ));
    };
    Ok(CliCommand::ExtMcp(crate::ext::McpSubcommand::Add {
        name,
        scope,
        transport,
        command,
        args: cmd_args,
        env,
        cwd,
        url,
        headers,
        enabled,
        idle_timeout_secs,
        description,
    }))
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
        return Err(CliParseError::MissingValue(
            rust_i18n::t!("cli.usage_ext_copy").to_string(),
        ));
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
            rust_i18n::t!("cli.conflict_official_scope").to_string(),
        ));
    }
    Ok(CliCommand::ExtSync {
        name,
        scope,
        official,
    })
}

enum ScopedArg {
    Help(HelpTopic),
    Value { value: String, scope: InstallScope },
}

fn parse_scoped_single_arg(
    args: &[String],
    help_topic: HelpTopic,
    missing_label: &str,
) -> Result<ScopedArg, CliParseError> {
    let mut scope = InstallScope::User;
    let mut value: Option<String> = None;
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Ok(ScopedArg::Help(help_topic)),
            "-l" | "--local" => scope = InstallScope::Project,
            other if other.starts_with('-') => {
                return Err(CliParseError::UnknownOption(other.to_owned()));
            }
            other => {
                if value.is_some() {
                    return Err(CliParseError::UnexpectedArgument(other.to_owned()));
                }
                value = Some(other.to_owned());
            }
        }
    }
    let Some(value) = value else {
        return Err(CliParseError::MissingValue(missing_label.to_owned()));
    };
    Ok(ScopedArg::Value { value, scope })
}

fn try_parse_extension_flag(
    args: &[String],
    index: usize,
    explicit_extensions: &mut Vec<PathBuf>,
) -> Result<Option<usize>, CliParseError> {
    let arg = args[index].as_str();
    match arg {
        "-e" | "--ext" | "--extension" => {
            let value = take_option_value(args, index, arg)?;
            explicit_extensions.push(PathBuf::from(value));
            Ok(Some(2))
        }
        other if other.starts_with("--ext=") || other.starts_with("--extension=") => {
            let value = split_inline_value(other)?;
            explicit_extensions.push(PathBuf::from(value));
            Ok(Some(1))
        }
        _ => Ok(None),
    }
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
