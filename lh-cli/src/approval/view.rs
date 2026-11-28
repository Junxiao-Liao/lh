use lh_core::{Action, Answer, ExecutionLocation, GrantScope, StoredGrantScope};
use rust_i18n::t;

use super::{
    answerer::ApprovalRequest,
    strings::{ALLOW_ONCE, ALLOW_PROJECT, ALLOW_SESSION, DENY, NO_REASON, RUNS_HOST, RUNS_SANDBOX, TITLE},
};
use crate::selection::Selection;

pub struct ApprovalView {
    pub title: String,
    pub action_line: String,
    pub location: ExecutionLocation,
    pub location_line: String,
    pub reason_line: String,
    pub review_body: Option<String>,
    pub selection: Selection,
    options: Vec<Answer>,
}

impl ApprovalView {
    pub fn new(request: &ApprovalRequest) -> Self {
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
        let mut selection = Selection::new(numbered_labels);
        selection.select_position(selection.len().saturating_sub(1));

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
            Action::WorkflowScript(script) => Some(bounded_body(&script.script, 60)),
            Action::ExternalPermission(permission) => Some(bounded_body(&permission.description, 60)),
            Action::MemoryWrite(write) => Some(bounded_body(&write.entry_text, 40)),
            _ => None,
        };
        Self {
            title: t!(TITLE, kind = request.action.kind()).to_string(),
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
        Action::PathRead(read) => format!("read {}", read.path.display()),
        Action::PathWrite(write) => format!("write {}", write.path.display()),
        Action::Egress(egress) => format!("connect {}", egress.host),
        Action::MemoryWrite(write) => {
            let title = write
                .entry_text
                .lines()
                .find_map(|line| line.strip_prefix("title: "))
                .unwrap_or_default();
            if title.is_empty() {
                format!("memory write {}", write.path.display())
            } else {
                format!("memory write {}: {}", write.path.display(), title)
            }
        }
        Action::SubagentSpawn(spawn) => {
            format!(
                "spawn {} with model {} for {}",
                spawn.agent, spawn.model, spawn.task_label
            )
        }
        Action::SubagentWrite(write) => {
            format!("spawn write-capable {} for {}", write.agent, write.task_label)
        }
        Action::WorkflowScript(script) => {
            format!(
                "run model-authored workflow {} with args {}",
                script.name, script.arguments
            )
        }
        Action::WorkflowFanout(fanout) => {
            format!("workflow {} starts child {}", fanout.name, fanout.child_count)
        }
        Action::ExternalPermission(permission) => {
            format!(
                "external agent {} (child {}) in this session: {}",
                permission.agent,
                permission.child_id.as_str(),
                permission.title
            )
        }
    }
}

fn bounded_body(text: &str, max_lines: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut body = lines[..lines.len().min(max_lines)].join("\n");
    if lines.len() > max_lines {
        body.push_str(&format!("\n… {} more lines", lines.len() - max_lines));
    }
    body
}
