use std::path::Path;

use lh_core::api::tools::{Action, ExecutionLocation, GrantKey, MemoryWriteKind, PathWriteKind};
use rust_i18n::t;

use super::{
    hidden_characters::visible_line,
    strings::{
        ALWAYS_COMMAND, ALWAYS_CONNECT, ALWAYS_READ, ALWAYS_SUBAGENT, ALWAYS_TOOL, ALWAYS_WORKFLOW,
        ALWAYS_WORKFLOW_AGENTS, ALWAYS_WRITE, ALWAYS_WRITING_SUBAGENT, CALL_TOOL, CHANGE_PATH,
        CONNECT, CREATE_PATH, DELETE_PATH, DIRECTORY, FORGET, IN_SANDBOX, OUTSIDE_SANDBOX,
        READ_PATH, REMEMBER, RUN_COMMAND, RUN_WORKFLOW, START_SUBAGENT, START_WRITING_SUBAGENT,
        UPDATE_MEMORY, WORKFLOW_AGENTS, WORKFLOW_ARGUMENTS,
    },
};

pub struct ActionContent {
    pub question: String,
    pub details: ActionDetails,
    pub place: Option<String>,
}

pub enum ActionDetails {
    None,
    Text(String),
    Diff(String),
}

impl ActionDetails {
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::None => None,
            Self::Text(text) | Self::Diff(text) => Some(text),
        }
    }
}

pub fn describe_action(action: &Action, workspace_root: &Path) -> ActionContent {
    let shown = |path: &Path| shown_path(path, workspace_root);
    let (question, details) = match action {
        Action::Command(command) => (
            t!(RUN_COMMAND),
            ActionDetails::Text(command.command.clone()),
        ),
        Action::PathRead(read) => (t!(READ_PATH, path = shown(&read.path)), ActionDetails::None),
        Action::PathWrite(write) => {
            let path = shown(&write.path);
            let question = match write.kind {
                PathWriteKind::Create => t!(CREATE_PATH, path = path),
                PathWriteKind::Change => t!(CHANGE_PATH, path = path),
                PathWriteKind::Delete => t!(DELETE_PATH, path = path),
            };
            (question, ActionDetails::Diff(write.diff.clone()))
        }
        Action::Egress(egress) => (
            t!(CONNECT, host = egress.host.as_str()),
            egress
                .command
                .clone()
                .map_or(ActionDetails::None, ActionDetails::Text),
        ),
        Action::MemoryWrite(write) => (
            match write.kind {
                MemoryWriteKind::Remember => t!(REMEMBER),
                MemoryWriteKind::Update => t!(UPDATE_MEMORY),
                MemoryWriteKind::Forget => t!(FORGET),
            },
            ActionDetails::Text(write.entry_text.clone()),
        ),
        Action::SubagentSpawn(spawn) => (
            t!(
                START_SUBAGENT,
                agent = spawn.agent.as_str(),
                model = spawn.model.as_str()
            ),
            ActionDetails::Text(spawn.task.clone()),
        ),
        Action::SubagentWrite(write) => (
            t!(START_WRITING_SUBAGENT, agent = write.agent.as_str()),
            ActionDetails::Text(write.task.clone()),
        ),
        Action::DynamicWorkflowScript(script) => (
            t!(RUN_WORKFLOW, name = script.name.as_str()),
            ActionDetails::Text(format!(
                "{}\n\n{}",
                t!(WORKFLOW_ARGUMENTS, arguments = script.arguments.as_str()),
                script.script
            )),
        ),
        Action::DynamicWorkflowFanout(fanout) => (
            t!(
                WORKFLOW_AGENTS,
                name = fanout.name.as_str(),
                count = fanout.child_count.saturating_sub(1)
            ),
            ActionDetails::None,
        ),
        Action::McpToolCall(call) => (
            t!(
                CALL_TOOL,
                tool = call.tool.as_str(),
                server = call.server.as_str()
            ),
            ActionDetails::Text(
                serde_json::to_string_pretty(&call.arguments)
                    .unwrap_or_else(|_| call.arguments.to_string()),
            ),
        ),
    };
    ActionContent {
        question: visible_line(&question),
        details,
        place: place(action, workspace_root).map(|text| visible_line(&text)),
    }
}

fn place(action: &Action, workspace_root: &Path) -> Option<String> {
    let Action::Command(command) = action else {
        return None;
    };
    let directory = (command.working_directory != workspace_root).then(|| {
        t!(
            DIRECTORY,
            directory = command.working_directory.display().to_string()
        )
    });
    let sandbox = cfg!(feature = "bundled").then(|| match command.location {
        ExecutionLocation::Sandbox => t!(IN_SANDBOX),
        ExecutionLocation::Host => t!(OUTSIDE_SANDBOX),
    });
    let parts = directory
        .into_iter()
        .chain(sandbox)
        .map(|part| part.into_owned())
        .collect::<Vec<_>>();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

pub fn describe_always(key: &GrantKey, workspace_root: &Path) -> String {
    let shown = |path: &Path| shown_path(path, workspace_root);
    let what = match key {
        GrantKey::Command {
            program,
            arguments,
            path_scope,
        } => t!(
            ALWAYS_COMMAND,
            command = std::iter::once(program.as_str())
                .chain(arguments.iter().map(String::as_str))
                .collect::<Vec<_>>()
                .join(" "),
            directory = path_scope.display().to_string()
        ),
        GrantKey::Path { path } => t!(ALWAYS_READ, path = shown(path)),
        GrantKey::PathWrite { path } => t!(ALWAYS_WRITE, path = shown(path)),
        GrantKey::Egress { host } => t!(ALWAYS_CONNECT, host = host.as_str()),
        GrantKey::SubagentModel { agent, model } => t!(
            ALWAYS_SUBAGENT,
            agent = agent.as_str(),
            model = model.as_str()
        ),
        GrantKey::SubagentWrite { agent, .. } => {
            t!(ALWAYS_WRITING_SUBAGENT, agent = agent.as_str())
        }
        GrantKey::DynamicWorkflowScript { .. } => t!(ALWAYS_WORKFLOW),
        GrantKey::DynamicWorkflowFanout => t!(ALWAYS_WORKFLOW_AGENTS),
        GrantKey::McpTool { server, tool } => {
            t!(ALWAYS_TOOL, tool = tool.as_str(), server = server.as_str())
        }
    };
    visible_line(&what)
}

fn shown_path(path: &Path, workspace_root: &Path) -> String {
    path.strip_prefix(workspace_root)
        .ok()
        .filter(|relative| !relative.as_os_str().is_empty())
        .unwrap_or(path)
        .display()
        .to_string()
}
