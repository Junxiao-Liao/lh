use std::{
    io::{self, Write},
    sync::{Arc, Mutex},
};

use lh_core::api::models::{RequestPause, Usage};
use lh_core::api::session::{EventSink, SessionEvent};
use lh_core::api::tools::ExecutionLocation;

use crate::engine::request_pause_text;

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
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let _ = writeln!(io::stdout().lock(), "{clean}");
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
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _ = writeln!(io::stderr().lock(), "{clean}");
    }

    fn clean_opt(&self, text: Option<&str>) -> Option<String> {
        text.map(|value| redact_text(&strip_ansi(value), &self.secrets))
    }

    fn emit_task_event(&self, task: &lh_core::api::session::TaskSummary) {
        self.emit_jsonl(&ExecJsonlEvent::Task {
            task_id: task.task_id.as_str().to_owned(),
            disposition: task.disposition.as_str(),
            state: task.state.as_str().to_owned(),
            label: redact_text(&strip_ansi(&task.label), &self.secrets),
            exit_code: task.exit_code,
        });
    }

    fn emit_turn(&self, phase: &'static str, ordinal: Option<i64>) {
        self.emit_jsonl(&ExecJsonlEvent::Turn { phase, ordinal });
    }

    fn emit_request_pause(&self, pause: RequestPause) {
        self.emit_diagnostic(&request_pause_text(&pause));
        self.emit_jsonl(&ExecJsonlEvent::RequestPaused {
            delay_ms: pause.delay.as_millis() as u64,
            reason: pause.reason,
        });
    }

    fn emit_child_event(&self, child: lh_core::api::session::ChildSummary) {
        self.emit_jsonl(&ExecJsonlEvent::Child {
            child_id: child.child_id.as_str().to_owned(),
            agent: child.agent,
            disposition: child.disposition.as_str(),
            state: child.state.as_str().to_owned(),
            model: child.model,
        });
    }
}

impl EventSink for HeadlessEventSink {
    fn emit(&self, event: SessionEvent) {
        match event {
            SessionEvent::TurnStarted => self.emit_turn("started", None),
            SessionEvent::TurnBoundary { ordinal } => {
                self.emit_turn("completed", Some(ordinal.0));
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
            SessionEvent::RequestPaused(pause) => self.emit_request_pause(pause),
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
                    exit_code: None,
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
                        outcome = outcome.as_str()
                    )
                    .as_ref(),
                );
                self.emit_jsonl(&ExecJsonlEvent::Tool {
                    phase: "completed",
                    call_id,
                    tool_name,
                    operation: None,
                    outcome: Some(outcome.as_str()),
                    exit_code: outcome.exit_code(),
                    execution_location: current_execution_location(),
                    bounded_output: self.clean_opt(bounded_output.as_deref()),
                    output_file: self.clean_opt(output_file.as_deref()),
                    duration_ms: Some(duration_ms),
                });
            }
            SessionEvent::BackgroundTaskStarted { task }
            | SessionEvent::BackgroundTaskUpdated { task } => self.emit_task_event(&task),
            SessionEvent::BackgroundTaskCompleted { task, notification }
            | SessionEvent::BackgroundTaskStalled { task, notification } => {
                self.emit_diagnostic(&notification);
                self.emit_task_event(&task);
            }
            SessionEvent::ChildStarted { child }
            | SessionEvent::ChildUpdated { child }
            | SessionEvent::ChildCompleted { child, .. } => self.emit_child_event(child),
            SessionEvent::SystemNotice { message }
            | SessionEvent::MemoryRebuildFailed { message }
            | SessionEvent::CompactionFailed { message } => self.emit_diagnostic(&message),
            SessionEvent::Diagnostic { source, message } => {
                self.emit_diagnostic(&format!("[{source}] {message}"));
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

fn request_kind_name(kind: lh_core::api::session::RequestKind) -> &'static str {
    match kind {
        lh_core::api::session::RequestKind::Turn => "turn",
        lh_core::api::session::RequestKind::Side => "side",
        lh_core::api::session::RequestKind::Summary => "summary",
        lh_core::api::session::RequestKind::DeepResearch => "deep_research",
        lh_core::api::session::RequestKind::Child => "child",
    }
}
