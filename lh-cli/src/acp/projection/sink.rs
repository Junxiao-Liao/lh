use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
};

use lh_core::api::{
    agents::render_subtask_report,
    session::{
        EntryPayload, EventSink, MessageEntry, PlanEntry, PlanEntryPriority, PlanEntryStatus,
        SessionEvent, SessionRunner, ToolOutcome, decode_entry,
    },
    tools::ToolRole,
};
use tokio::sync::mpsc;

use crate::{engine::request_pause_text, transcript::summarize_tool};

use crate::acp::domain::{
    DomainUpdate, NoticeSeverityIr, PlanItemIr, PlanPriorityIr, PlanStatusIr, ToolKindIr,
    ToolStatusIr, UsageSnapshot,
};

pub(crate) async fn project_entries(
    entries: &[MessageEntry],
    runner: &SessionRunner,
) -> Vec<DomainUpdate> {
    let project = runner.project_state();
    let mut updates = Vec::new();
    for entry in entries {
        let message_id = format!("entry-{}", entry.ordinal.0);
        match decode_entry(entry).with_output_files_resolved_in(&project) {
            EntryPayload::UserMessage(text) => {
                let display = crate::skills::display_text(&text).into_owned();
                updates.push(DomainUpdate::UserMessage {
                    message_id,
                    text: display,
                });
            }
            EntryPayload::AssistantMessage(text) => {
                updates.push(DomainUpdate::AgentMessage { message_id, text });
            }
            EntryPayload::PartialAssistant(partial) if !partial.text.trim().is_empty() => {
                updates.push(DomainUpdate::AgentMessage {
                    message_id,
                    text: format!("{}\n[interrupted]", partial.text),
                });
            }
            EntryPayload::ToolCall(call) => {
                updates.push(DomainUpdate::ToolCall {
                    title: summarize_tool(&call.tool_name, &call.arguments),
                    raw_input: raw_input(&call.arguments),
                    call_id: call.call_id,
                    kind: classify_tool_kind(&call.tool_name, runner.tool_role(&call.tool_name)),
                    tool_name: call.tool_name,
                    status: ToolStatusIr::Pending,
                    terminal_command: None,
                });
            }
            EntryPayload::ToolResult(result) => {
                let images = runner.tool_images(&result).await;
                let raw_output = serde_json::to_value(result.as_ref()).ok();
                let outcome = result.outcome();
                let child = result.child.clone();
                let output_file = result.file_with_more_output().map(|file| file.path.clone());
                updates.push(DomainUpdate::ToolFinished {
                    call_id: result.call_id,
                    tool_name: result.tool_name,
                    status: tool_status(outcome),
                    exit_code: outcome.exit_code(),
                    bounded_output: result.bounded_output,
                    output_file,
                    images,
                    raw_output,
                });
                if let Some(child) = child {
                    updates.push(DomainUpdate::SubagentUpdated {
                        child_id: child.child_id.as_str().to_owned(),
                        agent: child.agent,
                        state: child.status,
                        label: None,
                    });
                }
            }
            EntryPayload::SubtaskReport(report) => {
                let text = render_subtask_report(&report);
                updates.push(DomainUpdate::AgentMessage { message_id, text });
                updates.push(DomainUpdate::SubagentUpdated {
                    child_id: report.child_id.as_str().to_owned(),
                    agent: report.agent,
                    state: report.status,
                    label: None,
                });
            }
            _ => {}
        }
    }
    updates
}

pub(crate) fn plan_to_domain(entries: &[PlanEntry]) -> DomainUpdate {
    DomainUpdate::Plan {
        entries: entries.iter().map(plan_item_ir).collect(),
    }
}

pub(crate) struct DomainEventSink {
    tx: mpsc::UnboundedSender<DomainUpdate>,
    next_msg: AtomicU64,
    current_assistant_id: Mutex<Option<String>>,
    current_thought_id: Mutex<Option<String>>,
    compaction_seq: AtomicU64,
}

impl DomainEventSink {
    pub(crate) fn new(tx: mpsc::UnboundedSender<DomainUpdate>) -> Self {
        Self {
            tx,
            next_msg: AtomicU64::new(0),
            current_assistant_id: Mutex::new(None),
            current_thought_id: Mutex::new(None),
            compaction_seq: AtomicU64::new(0),
        }
    }

    fn active_id(&self, slot: &Mutex<Option<String>>, prefix: &str) -> String {
        let mut guard = slot
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match guard.as_ref() {
            Some(existing) => existing.clone(),
            None => {
                let seq = self.next_msg.fetch_add(1, Ordering::Relaxed) + 1;
                let fresh = format!("{prefix}-{seq}");
                *guard = Some(fresh.clone());
                fresh
            }
        }
    }

    fn take_or_alloc_id(&self, slot: &Mutex<Option<String>>, prefix: &str) -> String {
        let mut guard = slot
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(existing) = guard.take() {
            existing
        } else {
            let seq = self.next_msg.fetch_add(1, Ordering::Relaxed) + 1;
            format!("{prefix}-{seq}")
        }
    }

    fn send_notice(&self, severity: NoticeSeverityIr, message: String) {
        self.send(DomainUpdate::Notice { severity, message });
    }

    fn emit_notice(&self, event: SessionEvent) {
        match event {
            SessionEvent::SystemNotice { message } => {
                self.send_notice(NoticeSeverityIr::Info, message);
            }
            SessionEvent::RequestPaused(pause) => {
                self.send_notice(NoticeSeverityIr::Warning, request_pause_text(&pause));
            }
            SessionEvent::Diagnostic { source, message } => {
                self.send_notice(NoticeSeverityIr::Warning, format!("[{source}] {message}"));
            }
            SessionEvent::MemoryRebuildFailed { message } => {
                self.send_notice(NoticeSeverityIr::Warning, message);
            }
            SessionEvent::CompactionFailed { message } => {
                self.send_notice(NoticeSeverityIr::Error, message);
            }
            _ => {}
        }
    }

    fn send(&self, update: DomainUpdate) {
        let _ = self.tx.send(update);
    }
}

impl EventSink for DomainEventSink {
    fn emit(&self, event: SessionEvent) {
        match event {
            SessionEvent::AssistantAnswerRestarted => {
                self.take_or_alloc_id(&self.current_assistant_id, "agent-msg");
                self.take_or_alloc_id(&self.current_thought_id, "agent-thought");
            }
            SessionEvent::AssistantTextDelta { delta } => {
                let message_id = self.active_id(&self.current_assistant_id, "agent-msg");
                self.send(DomainUpdate::AgentMessageChunk { message_id, delta });
            }
            SessionEvent::AssistantThinkingDelta { delta } => {
                let message_id = self.active_id(&self.current_thought_id, "agent-thought");
                self.send(DomainUpdate::AgentThoughtChunk { message_id, delta });
            }
            SessionEvent::AssistantMessage { text, .. } => {
                let message_id = self.take_or_alloc_id(&self.current_assistant_id, "agent-msg");
                *self
                    .current_thought_id
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
                self.send(DomainUpdate::AgentMessage { message_id, text });
            }
            SessionEvent::ToolCallStarted {
                call_id,
                tool_name,
                role,
                operation,
                ..
            } => self.send(started_tool_call(call_id, tool_name, role, &operation)),
            SessionEvent::ToolProgress {
                call_id,
                tool_name,
                output_tail,
            } => {
                self.send(DomainUpdate::ToolProgress {
                    call_id,
                    tool_name,
                    output_tail,
                });
            }
            SessionEvent::ToolResultStored {
                call_id,
                tool_name,
                outcome,
                bounded_output,
                output_file,
                images,
                ..
            } => {
                self.send(DomainUpdate::ToolFinished {
                    call_id,
                    tool_name,
                    status: tool_status(outcome),
                    exit_code: outcome.exit_code(),
                    bounded_output,
                    output_file,
                    images,
                    raw_output: None,
                });
            }
            SessionEvent::ContextUsed { used, window } => {
                self.send(DomainUpdate::Usage(UsageSnapshot { used, size: window }));
            }
            SessionEvent::PlanUpdated { entries } => self.send(plan_to_domain(&entries)),
            SessionEvent::SystemNotice { .. }
            | SessionEvent::RequestPaused(_)
            | SessionEvent::Diagnostic { .. }
            | SessionEvent::MemoryRebuildFailed { .. }
            | SessionEvent::CompactionFailed { .. } => self.emit_notice(event),
            SessionEvent::CompactionCompleted { .. } => {
                let id = self.compaction_seq.fetch_add(1, Ordering::Relaxed) + 1;
                self.send(DomainUpdate::CompactionCompleted {
                    id: format!("compaction-{id}"),
                });
            }
            SessionEvent::ChildStarted { child }
            | SessionEvent::ChildUpdated { child }
            | SessionEvent::ChildCompleted { child, .. } => {
                self.send(DomainUpdate::SubagentUpdated {
                    child_id: child.child_id.as_str().to_owned(),
                    agent: child.agent,
                    state: child.state,
                    label: Some(child.label),
                });
            }
            _ => {}
        }
    }
}

fn started_tool_call(
    call_id: String,
    tool_name: String,
    role: ToolRole,
    operation: &str,
) -> DomainUpdate {
    let raw_input = raw_input(operation);
    let terminal_command = raw_input
        .get("command")
        .and_then(serde_json::Value::as_str)
        .filter(|_| tool_name == "bash")
        .map(str::to_owned);
    DomainUpdate::ToolCall {
        call_id,
        title: summarize_tool(&tool_name, operation),
        kind: classify_tool_kind(&tool_name, role),
        tool_name,
        status: ToolStatusIr::InProgress,
        raw_input,
        terminal_command,
    }
}

fn raw_input(operation: &str) -> serde_json::Value {
    serde_json::from_str(operation)
        .ok()
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({ "operation": operation }))
}

fn classify_tool_kind(name: &str, role: ToolRole) -> ToolKindIr {
    match (role, name) {
        (ToolRole::WebSearch, _) => ToolKindIr::Search,
        (ToolRole::WebFetch, _) => ToolKindIr::Fetch,
        (ToolRole::General, "read") => ToolKindIr::Read,
        (ToolRole::General, "edit" | "write") => ToolKindIr::Edit,
        (ToolRole::General, "bash") => ToolKindIr::Execute,
        (ToolRole::General, "plan" | "ask") => ToolKindIr::Think,
        (ToolRole::General, _) => ToolKindIr::Other,
    }
}

fn tool_status(outcome: ToolOutcome) -> ToolStatusIr {
    match outcome {
        ToolOutcome::Running => ToolStatusIr::InProgress,
        finished if finished.succeeded() => ToolStatusIr::Completed,
        _ => ToolStatusIr::Failed,
    }
}

fn plan_item_ir(entry: &PlanEntry) -> PlanItemIr {
    PlanItemIr {
        content: entry.content.clone(),
        priority: match entry.priority {
            PlanEntryPriority::High => PlanPriorityIr::High,
            PlanEntryPriority::Medium => PlanPriorityIr::Medium,
            PlanEntryPriority::Low => PlanPriorityIr::Low,
        },
        status: match entry.status {
            PlanEntryStatus::Pending => PlanStatusIr::Pending,
            PlanEntryStatus::InProgress => PlanStatusIr::InProgress,
            PlanEntryStatus::Completed => PlanStatusIr::Completed,
        },
    }
}
