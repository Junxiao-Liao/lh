//! The command registry. Only commands whose mechanisms exist are registered;
//! the rest arrive with their subsystems and stay hidden until then. Each
//! command names its argument shape so the surface asks in the right order.

use super::strings;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArgShape {
    /// Opens a surface; no typed argument.
    None,
    /// Free-form text.
    Text,
    /// A filtered selection; no typed choice.
    Selection,
    /// A selection first, then free-form text.
    ChoiceThenText,
}

#[derive(Clone, Copy, Debug)]
pub struct Command {
    pub name: &'static str,
    pub description_key: &'static str,
    pub args: ArgShape,
}

/// The commands available in this build. `/fork` and `/clone` arrive once
/// branch storage exists; `/export` once its mechanism is built.
pub fn registry() -> Vec<Command> {
    vec![
        Command { name: "login", description_key: strings::LOGIN, args: ArgShape::ChoiceThenText },
        Command { name: "logout", description_key: strings::LOGOUT, args: ArgShape::Selection },
        Command { name: "model", description_key: strings::MODEL, args: ArgShape::Selection },
        Command { name: "config", description_key: strings::CONFIG, args: ArgShape::None },
        Command { name: "session", description_key: strings::SESSION, args: ArgShape::Text },
        Command { name: "new", description_key: strings::NEW, args: ArgShape::None },
        Command { name: "resume", description_key: strings::RESUME, args: ArgShape::None },
        Command { name: "tree", description_key: strings::TREE, args: ArgShape::None },
        Command { name: "plan", description_key: strings::PLAN, args: ArgShape::None },
        Command { name: "btw", description_key: strings::BTW, args: ArgShape::Text },
        Command { name: "compact", description_key: strings::COMPACT, args: ArgShape::Text },
        Command { name: "context", description_key: strings::CONTEXT, args: ArgShape::None },
        Command { name: "help", description_key: strings::HELP, args: ArgShape::None },
        Command { name: "copy", description_key: strings::COPY, args: ArgShape::None },
        Command { name: "learn-auto", description_key: strings::LEARN_AUTO, args: ArgShape::None },
        Command { name: "subtask", description_key: strings::SUBTASK, args: ArgShape::ChoiceThenText },
        Command { name: "workflow", description_key: strings::WORKFLOW, args: ArgShape::ChoiceThenText },
        Command { name: "research", description_key: strings::RESEARCH, args: ArgShape::ChoiceThenText },
        Command { name: "reload", description_key: strings::RELOAD, args: ArgShape::None },
    ]
}

pub fn find(name: &str) -> Option<Command> {
    registry().into_iter().find(|command| command.name == name)
}

pub fn names() -> Vec<String> {
    registry()
        .into_iter()
        .map(|command| format!("/{}", command.name))
        .collect()
}