use std::{borrow::Cow, path::Path};

use lh_core::api::dynamic_workflows::dynamic_workflow_description;
use lh_core::api::tools::{
    Action, CommandAction, ExecutionLocation, GrantKey, PathWriteAction, PathWriteKind,
    program_command_line,
};
use rust_i18n::t;

use super::{
    hidden_characters::visible_line,
    strings::{
        ALWAYS_COMMAND, ALWAYS_COMMAND_TEXT, ALWAYS_CONNECT, ALWAYS_READ, ALWAYS_READ_DIRECTORY,
        ALWAYS_SUBAGENT, ALWAYS_TOOL, ALWAYS_WORKFLOW, ALWAYS_WORKFLOW_AGENTS, ALWAYS_WRITE,
        ALWAYS_WRITING_SUBAGENT, CALL_TOOL, CHANGE_PATH, CONNECT, CREATE_PATH, DELETE_PATH,
        DIRECTORY, EMPTY_FILE, IN_SANDBOX, OUTSIDE_SANDBOX, READ_PATH, RUN_COMMAND, RUN_WORKFLOW,
        SAME_CONTENT, SAVED_COMMAND_TEXT, START_SUBAGENT, START_WRITING_SUBAGENT, THIS_PROJECT,
        WORKFLOW_ARGUMENTS, WORKFLOW_DESCRIPTION, WORKFLOW_PHASES, WORKFLOW_SCRIPT,
    },
};
use crate::dynamic_workflows::{has_arguments, literal_phase_names};

pub struct ActionContent {
    pub question: String,
    pub details: ActionDetails,
    pub remark: Option<String>,
}

pub enum ActionDetails {
    None,
    Text(String),
    Diff(String),
    Workflow {
        overview: String,
        arguments: String,
        script: String,
    },
}

impl ActionDetails {
    pub fn workflow(script: &str, arguments: &str) -> Self {
        let phases: Vec<String> = literal_phase_names(script)
            .iter()
            .map(|name| visible_line(name))
            .collect();
        let phases = (!phases.is_empty())
            .then(|| t!(WORKFLOW_PHASES, phases = phases.join(" · ")).into_owned());
        let shown_arguments = has_arguments(arguments)
            .then(|| t!(WORKFLOW_ARGUMENTS, arguments = arguments).into_owned());
        let script_lines = t!(WORKFLOW_SCRIPT, count = script.lines().count()).into_owned();
        let description = dynamic_workflow_description(script).map(|description| {
            t!(
                WORKFLOW_DESCRIPTION,
                description = visible_line(&description)
            )
            .into_owned()
        });
        let overview: Vec<String> = description
            .into_iter()
            .chain(phases)
            .chain(shown_arguments)
            .chain([script_lines])
            .collect();
        Self::Workflow {
            overview: overview.join("\n"),
            arguments: arguments.to_owned(),
            script: script.to_owned(),
        }
    }

    pub fn text(&self) -> Option<Cow<'_, str>> {
        match self {
            Self::None => None,
            Self::Text(text) | Self::Diff(text) => Some(Cow::Borrowed(text)),
            Self::Workflow {
                arguments, script, ..
            } => Some(Cow::Owned(format!(
                "{}\n\n{script}",
                t!(WORKFLOW_ARGUMENTS, arguments = arguments.as_str())
            ))),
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
            ActionDetails::workflow(&script.script, &script.arguments),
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
    let remark = match action {
        Action::Command(command) => place(command, workspace_root),
        Action::PathWrite(write) => what_an_empty_diff_means(write),
        _ => None,
    };
    ActionContent {
        question: visible_line(&question),
        details,
        remark: remark.map(|text| visible_line(&text)),
    }
}

fn what_an_empty_diff_means(write: &PathWriteAction) -> Option<String> {
    let meaning = match write.kind {
        PathWriteKind::Create | PathWriteKind::Delete => EMPTY_FILE,
        PathWriteKind::Change => SAME_CONTENT,
    };
    (!write.diff.contains("\n@@ ")).then(|| t!(meaning).into_owned())
}

fn place(command: &CommandAction, workspace_root: &Path) -> Option<String> {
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
        .map(std::borrow::Cow::into_owned)
        .collect::<Vec<_>>();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

pub fn describe_saved_permission(key: &GrantKey, workspace_root: &Path) -> String {
    match key {
        GrantKey::CommandText { command, directory } => visible_line(&t!(
            SAVED_COMMAND_TEXT,
            command = command.as_str(),
            directory = shown_directory(directory, workspace_root)
        )),
        _ => describe_always(key, workspace_root),
    }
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
            command = program_command_line(program, arguments),
            directory = shown_directory(path_scope, workspace_root)
        ),
        GrantKey::CommandText { directory, .. } => t!(
            ALWAYS_COMMAND_TEXT,
            directory = shown_directory(directory, workspace_root)
        ),
        GrantKey::Path { path } if path.is_dir() => {
            t!(ALWAYS_READ_DIRECTORY, path = shown(path))
        }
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

fn shown_directory(directory: &Path, workspace_root: &Path) -> String {
    if directory == workspace_root {
        t!(THIS_PROJECT).into_owned()
    } else {
        shown_path(directory, workspace_root)
    }
}

fn shown_path(path: &Path, workspace_root: &Path) -> String {
    path.strip_prefix(workspace_root)
        .ok()
        .filter(|relative| !relative.as_os_str().is_empty())
        .unwrap_or(path)
        .display()
        .to_string()
}
