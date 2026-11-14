//! The capabilities an extension registers at load: tools, commands, hooks and
//! catalog readers. Handlers stay in the VM as closures; only this data crosses
//! to the host, which checks each kind against the manifest.

use serde_json::Value as Json;

use crate::extensions::scheme::sexpr::{self, Sexpr};

#[derive(Clone, Debug, PartialEq)]
pub enum Registration {
    Tool(ToolRegistration),
    Command(CommandRegistration),
    Hook(HookRegistration),
    CatalogReader(CatalogReaderRegistration),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolRegistration {
    pub name: String,
    pub description: String,
    pub input_schema: Json,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CommandRegistration {
    pub name: String,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HookRegistration {
    pub hook: HookKind,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CatalogReaderRegistration {
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HookKind {
    SessionStart,
    SessionEnd,
    TurnStart,
    TurnEnd,
    BeforeToolCall,
    AfterToolResult,
}

impl HookKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SessionStart => "session-start",
            Self::SessionEnd => "session-end",
            Self::TurnStart => "turn-start",
            Self::TurnEnd => "turn-end",
            Self::BeforeToolCall => "before-tool-call",
            Self::AfterToolResult => "after-tool-result",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "session-start" => Some(Self::SessionStart),
            "session-end" => Some(Self::SessionEnd),
            "turn-start" => Some(Self::TurnStart),
            "turn-end" => Some(Self::TurnEnd),
            "before-tool-call" => Some(Self::BeforeToolCall),
            "after-tool-result" => Some(Self::AfterToolResult),
            _ => None,
        }
    }
}

impl Registration {
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::Tool(_) => "tool",
            Self::Command(_) => "command",
            Self::Hook(_) => "hook",
            Self::CatalogReader(_) => "catalog-reader",
        }
    }

    /// Parses a registration request's arguments: a tagged list whose head names
    /// the kind. The tool schema crosses as an S-expression and becomes JSON.
    pub fn parse(arguments: &Sexpr) -> Result<Self, String> {
        let items = arguments
            .as_list()
            .ok_or_else(|| "registration must be a list".to_owned())?;
        let tag = items
            .first()
            .and_then(Sexpr::as_symbol)
            .ok_or_else(|| "registration needs a kind tag".to_owned())?;
        match tag {
            "tool" => {
                let name = string_at(items, 1, "tool name")?;
                let description = string_at(items, 2, "tool description")?;
                let schema = items
                    .get(3)
                    .ok_or_else(|| "tool needs an input schema".to_owned())?;
                Ok(Self::Tool(ToolRegistration {
                    name,
                    description,
                    input_schema: sexpr::to_json(schema),
                }))
            }
            "command" => {
                let name = string_at(items, 1, "command name")?;
                let description = string_at(items, 2, "command description")?;
                Ok(Self::Command(CommandRegistration { name, description }))
            }
            "hook" => {
                let hook = items
                    .get(1)
                    .and_then(Sexpr::as_symbol)
                    .ok_or_else(|| "hook needs a name".to_owned())?;
                let hook = HookKind::parse(hook).ok_or_else(|| format!("unknown hook {hook}"))?;
                Ok(Self::Hook(HookRegistration { hook }))
            }
            "catalog-reader" => {
                let name = string_at(items, 1, "catalog reader name")?;
                Ok(Self::CatalogReader(CatalogReaderRegistration { name }))
            }
            other => Err(format!("unknown registration kind {other}")),
        }
    }
}

fn string_at(items: &[Sexpr], index: usize, label: &str) -> Result<String, String> {
    items
        .get(index)
        .and_then(Sexpr::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("{label} must be a string"))
}
