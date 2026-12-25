use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Command(CommandAction),
    PathRead(PathReadAction),
    PathWrite(PathWriteAction),
    Egress(EgressAction),
    MemoryWrite(MemoryWriteAction),
    SubagentSpawn(SubagentSpawnAction),
    SubagentWrite(SubagentWriteAction),
    DynamicWorkflowScript(DynamicWorkflowScriptAction),
    DynamicWorkflowFanout(DynamicWorkflowFanoutAction),
    McpToolCall(McpToolCallAction),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandAction {
    pub command: String,
    pub working_directory: PathBuf,
    pub location: ExecutionLocation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathReadAction {
    pub path: PathBuf,
    pub location: ExecutionLocation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathWriteAction {
    pub path: PathBuf,
    pub location: ExecutionLocation,
    pub kind: PathWriteKind,
    pub diff: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathWriteKind {
    Create,
    Change,
    Delete,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EgressAction {
    pub host: String,
    pub command: Option<String>,
    pub web_request: Option<WebRequest>,
    pub location: ExecutionLocation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebRequest {
    pub method: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryWriteAction {
    pub path: PathBuf,
    pub kind: MemoryWriteKind,
    pub entry_text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemoryWriteKind {
    Remember,
    Update,
    Forget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubagentSpawnAction {
    pub agent: String,
    pub model: String,
    pub task: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubagentWriteAction {
    pub agent: String,
    pub task: String,
    pub policy_revision: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DynamicWorkflowScriptAction {
    pub name: String,
    pub digest: String,
    pub script: String,
    pub arguments: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DynamicWorkflowFanoutAction {
    pub name: String,
    pub child_count: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpToolCallAction {
    pub server: String,
    pub tool: String,
    pub arguments: serde_json::Value,
    pub read_only_hint: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExecutionLocation {
    #[default]
    Host,
    Sandbox,
}

impl ExecutionLocation {
    pub fn is_host(&self) -> bool {
        *self == Self::Host
    }
}

impl Action {
    pub fn location(&self) -> ExecutionLocation {
        match self {
            Self::Command(action) => action.location,
            Self::PathRead(action) => action.location,
            Self::PathWrite(action) => action.location,
            Self::Egress(action) => action.location,
            Self::MemoryWrite(_)
            | Self::SubagentSpawn(_)
            | Self::SubagentWrite(_)
            | Self::DynamicWorkflowScript(_)
            | Self::DynamicWorkflowFanout(_)
            | Self::McpToolCall(_) => ExecutionLocation::Host,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Command(_) => "command",
            Self::PathRead(_) => "path-read",
            Self::PathWrite(_) => "path-write",
            Self::Egress(_) => "egress",
            Self::MemoryWrite(_) => "memory-write",
            Self::SubagentSpawn(_) => "subagent-spawn",
            Self::SubagentWrite(_) => "subagent-write",
            Self::DynamicWorkflowScript(_) => "dynamic-workflow-script",
            Self::DynamicWorkflowFanout(_) => "dynamic-workflow-fanout",
            Self::McpToolCall(_) => "mcp-tool-call",
        }
    }

    pub fn resource(&self) -> String {
        match self {
            Self::Command(command) => command_resource(&command.command),
            Self::PathRead(read) => read.path.display().to_string(),
            Self::PathWrite(write) => write.path.display().to_string(),
            Self::Egress(egress) => egress.host.clone(),
            Self::MemoryWrite(write) => write.path.display().to_string(),
            Self::SubagentSpawn(spawn) => format!("{} {}", spawn.agent, spawn.model),
            Self::SubagentWrite(write) => write.agent.clone(),
            Self::DynamicWorkflowScript(script) => format!("{} {}", script.name, script.digest),
            Self::DynamicWorkflowFanout(fanout) => fanout.name.clone(),
            Self::McpToolCall(call) => format!("{}.{}", call.server, call.tool),
        }
    }
}

fn command_resource(command: &str) -> String {
    command
        .split_whitespace()
        .next()
        .unwrap_or(command)
        .chars()
        .take(200)
        .collect()
}

pub fn program_command_line(program: &str, args: &[String]) -> String {
    std::iter::once(program)
        .chain(args.iter().map(String::as_str))
        .map(quoted_word)
        .collect::<Vec<_>>()
        .join(" ")
}

fn quoted_word(word: &str) -> String {
    if !word.is_empty()
        && word.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(byte, b'-' | b'_' | b'.' | b'/' | b':' | b'=' | b'@')
        })
    {
        return word.to_owned();
    }
    format!("'{}'", word.replace('\'', "'\"'\"'"))
}
