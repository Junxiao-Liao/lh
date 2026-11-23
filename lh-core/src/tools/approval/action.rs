use std::path::PathBuf;

use crate::store::SessionId;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Command(CommandAction),
    PathRead(PathReadAction),
    PathWrite(PathWriteAction),
    Egress(EgressAction),
    MemoryWrite(MemoryWriteAction),
    SubagentSpawn(SubagentSpawnAction),
    SubagentWrite(SubagentWriteAction),
    WorkflowScript(WorkflowScriptAction),
    WorkflowFanout(WorkflowFanoutAction),
    ExternalPermission(ExternalPermissionAction),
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EgressAction {
    pub host: String,
    pub location: ExecutionLocation,
}

/// A project memory write. `entry_text` is the exact entry content the write
/// would land (or remove), so the reviewer and the user judge the content,
/// not just the path. This kind is never allowlisted or grantable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryWriteAction {
    pub path: PathBuf,
    pub entry_text: String,
}

/// A model-requested subagent model override (or a spawn with no configured
/// model). The grant is keyed by agent and model; an equal configured model
/// starts without a prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubagentSpawnAction {
    pub agent: String,
    pub model: String,
    pub task_label: String,
}

/// A spawn of the write-capable General agent. The grant is keyed by agent
/// and the code-owned tool-policy revision, so a policy change invalidates it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubagentWriteAction {
    pub agent: String,
    pub task_label: String,
    pub policy_revision: String,
}

/// A model-authored workflow run. The grant is keyed by the script's content
/// digest, so an edited script re-prompts. The reviewer and the user see the
/// script and its arguments, not just a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowScriptAction {
    pub name: String,
    pub digest: String,
    pub script: String,
    pub arguments: String,
}

/// A workflow run about to exceed the fan-out threshold. The project grant
/// lifts the prompt for every later run in the project; once covers this run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowFanoutAction {
    pub name: String,
    pub child_count: u64,
}

/// A permission request an external harness adapter routes to the parent
/// gate. The harness owns its grants and modes; lh stores no grant for a
/// foreign option, so this kind is never grantable. It runs on the host and
/// follows the mode transforms as a host-side mutation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalPermissionAction {
    pub agent: String,
    pub child_id: SessionId,
    pub title: String,
    pub description: String,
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
    /// Where the action will run. A memory write is harness-owned host state
    /// by definition, so it carries no location field.
    pub fn location(&self) -> ExecutionLocation {
        match self {
            Self::Command(action) => action.location,
            Self::PathRead(action) => action.location,
            Self::PathWrite(action) => action.location,
            Self::Egress(action) => action.location,
            Self::MemoryWrite(_)
            | Self::SubagentSpawn(_)
            | Self::SubagentWrite(_)
            | Self::WorkflowScript(_)
            | Self::WorkflowFanout(_)
            | Self::ExternalPermission(_) => ExecutionLocation::Host,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Command(_) => "command",
            Self::PathRead(_) => "path",
            Self::PathWrite(_) => "path-write",
            Self::Egress(_) => "egress",
            Self::MemoryWrite(_) => "memory-write",
            Self::SubagentSpawn(_) => "subagent-spawn",
            Self::SubagentWrite(_) => "subagent-write",
            Self::WorkflowScript(_) => "workflow-script",
            Self::WorkflowFanout(_) => "workflow-fanout",
            Self::ExternalPermission(_) => "external-permission",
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
            Self::WorkflowScript(script) => format!("{} {}", script.name, script.digest),
            Self::WorkflowFanout(fanout) => fanout.name.clone(),
            Self::ExternalPermission(permission) => {
                format!("{} {}", permission.agent, permission.title)
            }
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
