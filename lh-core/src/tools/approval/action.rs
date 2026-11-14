use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Command(CommandAction),
    PathRead(PathReadAction),
    PathWrite(PathWriteAction),
    Egress(EgressAction),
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecutionLocation {
    Host,
    Sandbox,
}

impl Action {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Command(_) => "command",
            Self::PathRead(_) => "path",
            Self::PathWrite(_) => "path-write",
            Self::Egress(_) => "egress",
        }
    }

    pub fn resource(&self) -> String {
        match self {
            Self::Command(command) => command_resource(&command.command),
            Self::PathRead(read) => read.path.display().to_string(),
            Self::PathWrite(write) => write.path.display().to_string(),
            Self::Egress(egress) => egress.host.clone(),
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
