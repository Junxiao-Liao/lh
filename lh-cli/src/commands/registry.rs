use super::strings;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArgShape {
    None,
    Text,
    Selection,
    ChoiceThenText,
}

#[derive(Clone, Copy, Debug)]
pub struct Command {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub description_key: &'static str,
    pub args: ArgShape,
}

impl Command {
    pub fn display_label(&self) -> String {
        if self.aliases.is_empty() {
            format!("/{}", self.name)
        } else {
            let aliases = self
                .aliases
                .iter()
                .map(|alias| format!("/{alias}"))
                .collect::<Vec<_>>()
                .join(", ");
            format!("/{} ({aliases})", self.name)
        }
    }
}

pub fn registry() -> Vec<Command> {
    vec![
        Command {
            name: "login",
            aliases: &["connect"],
            description_key: strings::LOGIN,
            args: ArgShape::ChoiceThenText,
        },
        Command {
            name: "logout",
            aliases: &[],
            description_key: strings::LOGOUT,
            args: ArgShape::Selection,
        },
        Command {
            name: "model",
            aliases: &[],
            description_key: strings::MODEL,
            args: ArgShape::Selection,
        },
        Command {
            name: "effort",
            aliases: &["thinking"],
            description_key: strings::EFFORT,
            args: ArgShape::Selection,
        },
        Command {
            name: "config",
            aliases: &[],
            description_key: strings::CONFIG,
            args: ArgShape::None,
        },
        Command {
            name: "skills",
            aliases: &[],
            description_key: strings::SKILLS,
            args: ArgShape::None,
        },
        Command {
            name: "setup",
            aliases: &[],
            description_key: strings::SETUP,
            args: ArgShape::None,
        },
        Command {
            name: "new",
            aliases: &[],
            description_key: strings::NEW,
            args: ArgShape::None,
        },
        Command {
            name: "resume",
            aliases: &["session"],
            description_key: strings::RESUME,
            args: ArgShape::Selection,
        },
        Command {
            name: "tree",
            aliases: &[],
            description_key: strings::TREE,
            args: ArgShape::None,
        },
        Command {
            name: "fork",
            aliases: &[],
            description_key: strings::FORK,
            args: ArgShape::None,
        },
        Command {
            name: "clone",
            aliases: &[],
            description_key: strings::CLONE,
            args: ArgShape::None,
        },
        Command {
            name: "plan",
            aliases: &[],
            description_key: strings::PLAN,
            args: ArgShape::None,
        },
        Command {
            name: "btw",
            aliases: &[],
            description_key: strings::BTW,
            args: ArgShape::Text,
        },
        Command {
            name: "compact",
            aliases: &[],
            description_key: strings::COMPACT,
            args: ArgShape::Text,
        },
        Command {
            name: "context",
            aliases: &[],
            description_key: strings::CONTEXT,
            args: ArgShape::None,
        },
        Command {
            name: "help",
            aliases: &[],
            description_key: strings::HELP,
            args: ArgShape::None,
        },
        Command {
            name: "copy",
            aliases: &[],
            description_key: strings::COPY,
            args: ArgShape::None,
        },
        Command {
            name: "export",
            aliases: &[],
            description_key: strings::EXPORT,
            args: ArgShape::None,
        },
        Command {
            name: "learn-auto",
            aliases: &[],
            description_key: strings::LEARN_AUTO,
            args: ArgShape::None,
        },
        Command {
            name: "subtask",
            aliases: &[],
            description_key: strings::SUBTASK,
            args: ArgShape::ChoiceThenText,
        },
        Command {
            name: "dynamic-workflow",
            aliases: &[],
            description_key: strings::DYNAMIC_WORKFLOW,
            args: ArgShape::ChoiceThenText,
        },
        Command {
            name: "deep-research",
            aliases: &[],
            description_key: strings::DEEP_RESEARCH,
            args: ArgShape::ChoiceThenText,
        },
        Command {
            name: "reload",
            aliases: &[],
            description_key: strings::RELOAD,
            args: ArgShape::None,
        },
    ]
}

pub fn find(name: &str) -> Option<Command> {
    registry()
        .into_iter()
        .find(|command| command.name == name || command.aliases.contains(&name))
}

pub fn names() -> Vec<String> {
    registry()
        .into_iter()
        .map(|command| command.display_label())
        .collect()
}
