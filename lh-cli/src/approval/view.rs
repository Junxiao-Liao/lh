//! The approval modal state. Focus starts on deny; arrows move between the
//! grant scopes and Enter confirms the focused one. Nothing is typed to answer.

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
    pub location_line: String,
    pub reason_line: String,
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

        let mut selection = Selection::new(labels);
        // Focus starts on deny, the last option.
        for _ in 0..selection.len().saturating_sub(1) {
            selection.move_down();
        }

        let location_line = match request.location {
            ExecutionLocation::Host => t!(RUNS_HOST).to_string(),
            ExecutionLocation::Sandbox => t!(RUNS_SANDBOX).to_string(),
        };
        let reason_line = if request.reason.is_empty() {
            t!(NO_REASON).to_string()
        } else {
            request.reason.clone()
        };
        Self {
            title: t!(TITLE, kind = request.action.kind()).to_string(),
            action_line: action_line(&request.action),
            location_line,
            reason_line,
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
    }
}