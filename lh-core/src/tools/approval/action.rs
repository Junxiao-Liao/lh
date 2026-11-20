use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Command(CommandAction),
    PathRead(PathReadAction),
    PathWrite(PathWriteAction),
    Egress(EgressAction),
    MemoryWrite(MemoryWriteAction),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandAction {
    pub command: String,
    pub working_directory: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathReadAction {
    pub path: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathWriteAction {
    pub path: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EgressAction {
    pub host: String,
}

/// A project memory write. `entry_text` is the exact entry content the write
/// would land (or remove), so the reviewer and the user judge the content,
/// not just the path. This kind is never allowlisted or grantable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryWriteAction {
    pub path: PathBuf,
    pub entry_text: String,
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
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Command(_) => "command",
            Self::PathRead(_) => "path",
            Self::PathWrite(_) => "path-write",
            Self::Egress(_) => "egress",
            Self::MemoryWrite(_) => "memory-write",
        }
    }

    pub fn resource(&self) -> String {
        match self {
            Self::Command(command) => command_resource(&command.command),
            Self::PathRead(read) => read.path.display().to_string(),
            Self::PathWrite(write) => write.path.display().to_string(),
            Self::Egress(egress) => egress.host.clone(),
            Self::MemoryWrite(write) => write.path.display().to_string(),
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
