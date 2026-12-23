use std::path::Path;

use lh_core::api::tools::{Action, Answer, ExecutionLocation, GrantScope, StoredGrantScope};
use rust_i18n::t;

use super::{
    answerer::ApprovalRequest,
    strings::{
        ACTION_CONNECT, ACTION_DYNAMIC_WORKFLOW_FANOUT, ACTION_DYNAMIC_WORKFLOW_SCRIPT,
        ACTION_MCP_TOOL_CALL, ACTION_MEMORY_WRITE, ACTION_MEMORY_WRITE_TITLED, ACTION_READ,
        ACTION_SUBAGENT_SPAWN, ACTION_SUBAGENT_WRITE, ACTION_WRITE, ALLOW_ONCE, ALLOW_PROJECT,
        ALLOW_SESSION, DENY, NO_REASON, PANEL_COMMAND, PANEL_DYNAMIC_WORKFLOW, PANEL_EGRESS,
        PANEL_MCP_TOOL, PANEL_MEMORY_ENTRY, PANEL_MEMORY_WRITE, PANEL_READ_PATH, PANEL_SCRIPT,
        PANEL_SUBAGENT, PANEL_WRITE_PATH, RUNS_HOST, RUNS_SANDBOX, TITLE,
    },
};
use crate::selection::Selection;

pub struct ApprovalView {
    pub title: String,
    pub action_line: String,
    pub location: ExecutionLocation,
    pub location_line: String,
    pub reason_line: String,
    pub review_body: Option<String>,
    pub action_kind: String,
    pub action_panel_title: String,
    pub review_panel_title: Option<String>,
    pub working_directory: Option<String>,
    pub selection: Selection,
    options: Vec<Answer>,
}

impl ApprovalView {
    pub fn new(request: &ApprovalRequest, workspace_root: &Path) -> Self {
        let mut labels = Vec::new();
        let mut options = Vec::new();
        for scope in &request.scopes {
            let (label, answer) = match scope {
                GrantScope::Once => (t!(ALLOW_ONCE).to_string(), Answer::Once),
                GrantScope::Session => (
                    t!(ALLOW_SESSION).to_string(),
                    Answer::Forever(StoredGrantScope::Session),
                ),
                GrantScope::Project => (
                    t!(ALLOW_PROJECT).to_string(),
                    Answer::Forever(StoredGrantScope::Project),
                ),
            };
            labels.push(label);
            options.push(answer);
        }
        labels.push(t!(DENY).to_string());
        options.push(Answer::Reject);

        let numbered_labels: Vec<String> = labels
            .iter()
            .enumerate()
            .map(|(index, label)| format!("[{}] {label}", index + 1))
            .collect();
        let selection = Selection::new(numbered_labels);

        let location_line = match request.location {
            ExecutionLocation::Host => t!(RUNS_HOST).to_string(),
            ExecutionLocation::Sandbox => t!(RUNS_SANDBOX).to_string(),
        };
        let reason_line = if request.reason.is_empty() {
            t!(NO_REASON).to_string()
        } else {
            request.reason.clone()
        };
        let review_body = match &request.action {
            Action::Egress(egress) => egress.command.clone(),
            Action::DynamicWorkflowScript(script) => Some(script.script.clone()),
            Action::MemoryWrite(write) => Some(write.entry_text.clone()),
            _ => None,
        };
        let (action_panel_title, review_panel_title) = match &request.action {
            Action::Command(_) => (t!(PANEL_COMMAND).to_string(), None),
            Action::PathRead(_) => (t!(PANEL_READ_PATH).to_string(), None),
            Action::PathWrite(_) => (t!(PANEL_WRITE_PATH).to_string(), None),
            Action::Egress(egress) => (
                t!(PANEL_EGRESS).to_string(),
                egress
                    .command
                    .as_ref()
                    .map(|_| t!(PANEL_COMMAND).to_string()),
            ),
            Action::MemoryWrite(_) => (
                t!(PANEL_MEMORY_WRITE).to_string(),
                Some(t!(PANEL_MEMORY_ENTRY).to_string()),
            ),
            Action::SubagentSpawn(_) | Action::SubagentWrite(_) => {
                (t!(PANEL_SUBAGENT).to_string(), None)
            }
            Action::DynamicWorkflowScript(_) => (
                t!(PANEL_DYNAMIC_WORKFLOW).to_string(),
                Some(t!(PANEL_SCRIPT).to_string()),
            ),
            Action::DynamicWorkflowFanout(_) => (t!(PANEL_DYNAMIC_WORKFLOW).to_string(), None),
            Action::McpToolCall(_) => (t!(PANEL_MCP_TOOL).to_string(), None),
        };
        let working_directory = match &request.action {
            Action::Command(command) if command.working_directory != workspace_root => {
                Some(command.working_directory.display().to_string())
            }
            _ => None,
        };
        Self {
            title: t!(TITLE, kind = request.action.kind()).to_string(),
            action_kind: request.action.kind().to_owned(),
            action_panel_title,
            review_panel_title,
            working_directory,
            action_line: action_line(&request.action),
            location: request.location,
            location_line,
            reason_line,
            review_body,
            selection,
            options,
        }
    }

    pub fn answer(&self) -> Answer {
        self.selection
            .selected_index()
            .and_then(|index| self.options.get(index).copied())
            .unwrap_or(Answer::Reject)
    }

    pub fn quick_answer(&self, ch: char) -> Option<Answer> {
        let lower = ch.to_ascii_lowercase();
        if lower == 'n' {
            return Some(Answer::Reject);
        }
        if let Some(digit) = lower.to_digit(10)
            && digit >= 1
        {
            return self.options.get((digit - 1) as usize).copied();
        }
        None
    }
}

fn action_line(action: &Action) -> String {
    match action {
        Action::Command(command) => command.command.clone(),
        Action::PathRead(read) => {
            t!(ACTION_READ, path = read.path.display().to_string()).to_string()
        }
        Action::PathWrite(write) => {
            t!(ACTION_WRITE, path = write.path.display().to_string()).to_string()
        }
        Action::Egress(egress) => t!(ACTION_CONNECT, host = egress.host.clone()).to_string(),
        Action::MemoryWrite(write) => {
            let title = write
                .entry_text
                .lines()
                .find_map(|line| line.strip_prefix("title: "))
                .unwrap_or_default();
            if title.is_empty() {
                t!(ACTION_MEMORY_WRITE, path = write.path.display().to_string()).to_string()
            } else {
                t!(
                    ACTION_MEMORY_WRITE_TITLED,
                    path = write.path.display().to_string(),
                    title = title
                )
                .to_string()
            }
        }
        Action::SubagentSpawn(spawn) => t!(
            ACTION_SUBAGENT_SPAWN,
            agent = spawn.agent.clone(),
            model = spawn.model.clone(),
            task = spawn.task_label.clone()
        )
        .to_string(),
        Action::SubagentWrite(write) => t!(
            ACTION_SUBAGENT_WRITE,
            agent = write.agent.clone(),
            task = write.task_label.clone()
        )
        .to_string(),
        Action::DynamicWorkflowScript(script) => t!(
            ACTION_DYNAMIC_WORKFLOW_SCRIPT,
            name = script.name.clone(),
            arguments = script.arguments.clone()
        )
        .to_string(),
        Action::DynamicWorkflowFanout(fanout) => t!(
            ACTION_DYNAMIC_WORKFLOW_FANOUT,
            name = fanout.name.clone(),
            count = fanout.child_count
        )
        .to_string(),
        Action::McpToolCall(call) => t!(
            ACTION_MCP_TOOL_CALL,
            server = call.server.clone(),
            tool = call.tool.clone()
        )
        .to_string(),
    }
}
