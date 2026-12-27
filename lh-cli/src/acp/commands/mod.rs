mod export;
mod handlers;

use lh_core::api::{session::NativeDelegation, storage::TimestampMs};
use rust_i18n::t;

use crate::{
    commands::{ArgShape, find, moved_command, parse, registry, strings},
    goal::GoalCommand,
    skills::slash_available,
};

use super::{domain::CommandDescriptor, runtime::AcpSession};

pub(super) const ACP_COMMANDS: &[&str] = &[
    "session", "plan", "goal", "context", "compact", "btw", "tree", "subtask", "reload", "skills",
    "config", "export", "help",
];

const DELEGATING_COMMAND: &str = "subtask";

pub(super) enum SlashDisposition {
    NotSlash,
    Handled { output: String },
    Cancelled,
    Failed { message: String },
    ForwardPrompt { text: String },
}

pub(super) fn available_commands(
    catalog: &lh_core::api::skills::SkillCatalog,
    native_delegation: NativeDelegation,
) -> Vec<CommandDescriptor> {
    let mut items = Vec::new();
    let registered = registry();
    let offered = ACP_COMMANDS.iter().filter(|name| {
        native_delegation == NativeDelegation::Enabled || **name != DELEGATING_COMMAND
    });
    for &name in offered {
        if name == "session" {
            items.push(CommandDescriptor {
                name: "session".to_owned(),
                description: t!(super::strings::COMMAND_SESSION_DESCRIPTION).to_string(),
                input_hint: None,
            });
            continue;
        }
        if let Some(command) = registered.iter().find(|cmd| cmd.name == name) {
            let input_hint = match name {
                "export" => Some(t!(super::strings::HINT_EXPORT_ARGS).to_string()),
                "goal" => Some(t!(super::strings::HINT_GOAL_ARGS).to_string()),
                "tree" => Some(t!(super::strings::HINT_TREE_ARGS).to_string()),
                _ => command_input_hint(command.args),
            };
            items.push(CommandDescriptor {
                name: command.name.to_owned(),
                description: t!(command.description_key).to_string(),
                input_hint,
            });
        }
    }
    let skill_hint = t!(crate::skills::strings::ARGS_HINT).to_string();
    for skill in catalog
        .summaries
        .iter()
        .filter(|skill| slash_available(&skill.name))
    {
        items.push(CommandDescriptor {
            name: skill.name.clone(),
            description: skill.description.clone(),
            input_hint: Some(skill_hint.clone()),
        });
    }
    items
}

pub(super) async fn try_execute_slash(
    input: &str,
    session: &AcpSession,
    now: TimestampMs,
) -> SlashDisposition {
    let Some(invocation) = parse(input) else {
        return SlashDisposition::NotSlash;
    };
    if ACP_COMMANDS.contains(&invocation.name.as_str()) || find(&invocation.name).is_some() {
        return Box::pin(handlers::execute_command(
            &invocation.name,
            &invocation.args,
            session,
            now,
        ))
        .await;
    }
    if let Some(message) = moved_command(&invocation.name) {
        return SlashDisposition::Failed { message };
    }
    if !slash_available(&invocation.name) {
        return SlashDisposition::NotSlash;
    }
    let root = session.workspace.root.clone();
    let cwd = session.cwd.clone();
    let home = session.workspace.home.clone();
    let skill_name = invocation.name.clone();
    let loaded = tokio::task::spawn_blocking(move || {
        lh_core::bootstrap::load_skill(&root, Some(&cwd), Some(&home), &skill_name)
    })
    .await
    .ok()
    .flatten();
    let Some(skill) = loaded else {
        return SlashDisposition::NotSlash;
    };
    if skill.body.trim().is_empty() {
        return SlashDisposition::Failed {
            message: t!(
                crate::skills::strings::EMPTY_BODY,
                name = invocation.name.as_str()
            )
            .to_string(),
        };
    }
    SlashDisposition::ForwardPrompt {
        text: crate::skills::expand_skill(&skill, &invocation.args),
    }
}

pub(super) async fn answer_during_turn(
    input: &str,
    session: &AcpSession,
    now: TimestampMs,
) -> Option<SlashDisposition> {
    let invocation = parse(input).filter(|invocation| invocation.name == "goal")?;
    if GoalCommand::parse(&invocation.args).starts_a_turn() {
        return None;
    }
    Some(try_execute_slash(input, session, now).await)
}

fn command_input_hint(shape: ArgShape) -> Option<String> {
    match shape {
        ArgShape::None => None,
        ArgShape::Text | ArgShape::OptionalText => {
            Some(t!(super::strings::HINT_ARGUMENTS).to_string())
        }
        ArgShape::Selection => Some(t!(super::strings::HINT_SELECTION).to_string()),
        ArgShape::ChoiceThenText => Some(t!(super::strings::HINT_CHOICE_ARGUMENTS).to_string()),
    }
}

pub(super) fn usage_failure(name: &str) -> SlashDisposition {
    let args = match find(name).map(|command| command.args) {
        Some(ArgShape::None) | None => "",
        Some(ArgShape::Text) => "<text>",
        Some(ArgShape::OptionalText) => "[text]",
        Some(ArgShape::Selection) => "<selection>",
        Some(ArgShape::ChoiceThenText) => "<choice> <text>",
    };
    SlashDisposition::Failed {
        message: t!(strings::USAGE, name = name, args = args).to_string(),
    }
}
