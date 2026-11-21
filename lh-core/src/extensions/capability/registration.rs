//! The capabilities an extension registers at load: tools, commands, hooks and
//! catalog readers. Handlers stay in the Lua state; only this data crosses to
//! the host, which checks each kind against the manifest.

use serde_json::Value as Json;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
}