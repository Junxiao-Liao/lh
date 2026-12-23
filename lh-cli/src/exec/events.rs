use std::sync::{Arc, Mutex};

use lh_core::api::models::Usage;
use lh_core::api::session::{EventSink, SessionEvent, ToolOutcome};
use lh_core::api::tools::ExecutionLocation;

use super::{
    args::ExecOutputMode,
    output::{ExecJsonlEvent, UsageOutput, redact_text, strip_ansi},
};

pub(super) struct HeadlessEventSink {
    output_mode: ExecOutputMode,
    quiet: bool,
    secrets: Arc<Vec<String>>,
    stdout_lock: Mutex<()>,
    stderr_lock: Mutex<()>,
}

impl HeadlessEventSink {
    pub(super) fn new(output_mode: ExecOutputMode, quiet: bool, secrets: Arc<Vec<String>>) -> Self {
        Self {
            output_mode,
            quiet,
            secrets,
            stdout_lock: Mutex::new(()),
            stderr_lock: Mutex::new(()),
        }
    }

    pub(super) fn emit_jsonl(&self, event: &ExecJsonlEvent) {
        if self.output_mode != ExecOutputMode::Jsonl {
            return;
        }
        if let Ok(line) = serde_json::to_string(event) {
            let clean = redact_text(&strip_ansi(&line), &self.secrets);
            let _guard = self
                .stdout_lock
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            println!("{clean}");
        }
    }

    pub(super) fn emit_diagnostic(&self, message: &str) {
        if self.quiet {
            return;
        }
        let clean = redact_text(&strip_ansi(message), &self.secrets);
        let _guard = self
            .stderr_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        eprintln!("{clean}");
    }

    fn clean_opt(&self, text: Option<&str>) -> Option<String> {
        text.map(|value| redact_text(&strip_ansi(value), &self.secrets))
    }
}

impl EventSink for HeadlessEventSink {
    fn emit(&self, event: SessionEvent) {
        match event {
            SessionEvent::TurnStarted => {
                self.emit_jsonl(&ExecJsonlEvent::Turn {
                    phase: "started",
                    ordinal: None,
                });
            }
            SessionEvent::TurnBoundary { ordinal } => {
                self.emit_jsonl(&ExecJsonlEvent::Turn {
                    phase: "completed",
                    ordinal: Some(ordinal.0),
                });
            }
            SessionEvent::RequestCompleted {
                kind,
                usage,
                duration_ms,
            } => {
                self.emit_jsonl(&ExecJsonlEvent::Usage {
                    kind: request_kind_name(kind),
                    duration_ms,
                    usage: usage.map(UsageOutput::from),
                });
            }
            SessionEvent::ToolCallStarted {
                call_id,
                tool_name,
                operation,
                ..
            } => {
                self.emit_diagnostic(
                    rust_i18n::t!(
                        crate::strings::EXEC_TOOL_STARTED,
                        tool = tool_name.as_str(),
                        call = call_id.as_str()
                    )
                    .as_ref(),
                );
                self.emit_jsonl(&ExecJsonlEvent::Tool {
                    phase: "started",
                    call_id,
                    tool_name,
                    operation: self.clean_opt(Some(&operation)),
                    outcome: None,
                    execution_location: current_execution_location(),
                    bounded_output: None,
                    output_file: None,
                    duration_ms: None,
                });
            }
            SessionEvent::ToolResultStored {
                call_id,
                tool_name,
                outcome,
                bounded_output,
                output_file,
                duration_ms,
                ..
            } => {
                self.emit_diagnostic(
                    rust_i18n::t!(
                        crate::strings::EXEC_TOOL_FINISHED,
                        tool = tool_name.as_str(),
                        call = call_id.as_str(),
                        outcome = tool_outcome_name(outcome)
                    )
                    .as_ref(),
                );
                self.emit_jsonl(&ExecJsonlEvent::Tool {
                    phase: "completed",
                    call_id,
                    tool_name,
                    operation: None,
                    outcome: Some(tool_outcome_name(outcome)),
                    execution_location: current_execution_location(),
                    bounded_output: self.clean_opt(bounded_output.as_deref()),
                    output_file: self.clean_opt(output_file.as_deref()),
                    duration_ms: Some(duration_ms),
                });
            }
            SessionEvent::BackgroundTaskStarted { task }
            | SessionEvent::BackgroundTaskUpdated { task } => {
                self.emit_jsonl(&ExecJsonlEvent::Task {
                    task_id: task.task_id.as_str().to_owned(),
                    disposition: task.disposition.as_str(),
                    state: task.state.as_str().to_owned(),
                    label: redact_text(&strip_ansi(&task.label), &self.secrets),
                    exit_code: task.exit_code,
                });
            }
            SessionEvent::BackgroundTaskCompleted { task, notification }
            | SessionEvent::BackgroundTaskStalled { task, notification } => {
                self.emit_diagnostic(&notification);
                self.emit_jsonl(&ExecJsonlEvent::Task {
                    task_id: task.task_id.as_str().to_owned(),
                    disposition: task.disposition.as_str(),
                    state: task.state.as_str().to_owned(),
                    label: redact_text(&strip_ansi(&task.label), &self.secrets),
                    exit_code: task.exit_code,
                });
            }
            SessionEvent::ChildStarted { child } | SessionEvent::ChildUpdated { child } => {
                self.emit_jsonl(&ExecJsonlEvent::Child {
                    child_id: child.child_id.as_str().to_owned(),
                    agent: child.agent,
                    disposition: child.disposition.as_str(),
                    state: child.state.as_str().to_owned(),
                    model: child.model,
                });
            }
            SessionEvent::ChildCompleted { child, .. } => {
                self.emit_jsonl(&ExecJsonlEvent::Child {
                    child_id: child.child_id.as_str().to_owned(),
                    agent: child.agent,
                    disposition: child.disposition.as_str(),
                    state: child.state.as_str().to_owned(),
                    model: child.model,
                });
            }
            SessionEvent::SystemNotice { message } => {
                self.emit_diagnostic(&message);
            }
            SessionEvent::Diagnostic { source, message } => {
                self.emit_diagnostic(&format!("[{source}] {message}"));
            }
            SessionEvent::MemoryRebuildFailed { message }
            | SessionEvent::CompactionFailed { message } => {
                self.emit_diagnostic(&message);
            }
            _ => {}
        }
    }
}

pub(super) fn current_execution_location() -> &'static str {
    let location = if cfg!(feature = "bundled") {
        ExecutionLocation::Sandbox
    } else {
        ExecutionLocation::Host
    };
    match location {
        ExecutionLocation::Sandbox => "sandbox",
        ExecutionLocation::Host => "host",
    }
}

impl From<Usage> for UsageOutput {
    fn from(value: Usage) -> Self {
        Self {
            uncached_input: value.uncached_input,
            cache_read: value.cache_read,
            cache_write: value.cache_write,
            output: value.output,
            reasoning: value.reasoning,
        }
    }
}

fn tool_outcome_name(outcome: ToolOutcome) -> &'static str {
    match outcome {
        ToolOutcome::Completed => "completed",
        ToolOutcome::Running => "running",
        ToolOutcome::Failed => "failed",
        ToolOutcome::Rejected => "rejected",
        ToolOutcome::Interrupted => "interrupted",
        ToolOutcome::Unknown => "unknown",
    }
}

fn request_kind_name(kind: lh_core::api::session::RequestKind) -> &'static str {
    match kind {
        lh_core::api::session::RequestKind::Turn => "turn",
        lh_core::api::session::RequestKind::Side => "side",
        lh_core::api::session::RequestKind::Summary => "summary",
        lh_core::api::session::RequestKind::DeepResearch => "deep_research",
        lh_core::api::session::RequestKind::Child => "child",
    }
}
