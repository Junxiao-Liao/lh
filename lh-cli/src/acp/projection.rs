use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
};

use agent_client_protocol::{v1, v2};
use base64::Engine;
use lh_core::api::agents::render_subtask_report;
use lh_core::api::session::{EntryPayload, EventSink, MessageEntry, PlanEntry, PlanEntryPriority, PlanEntryStatus, SessionEvent, TaskState, ToolOutcome, decode_entry};
use lh_core::api::tools::ExecutionOutcome;
use tokio::sync::mpsc;

use super::{
    capabilities::SESSION_PLAN_ID,
    domain::{
        DomainUpdate, NoticeSeverityIr, PlanItemIr, PlanPriorityIr, PlanStatusIr, ToolKindIr,
        ToolStatusIr, UsageSnapshot,
    },
};

#[derive(Clone, Debug)]
pub struct ReplayOptions {
    pub notices_supported: bool,
    pub compaction_supported: bool,
}

pub fn project_entries(entries: &[MessageEntry]) -> Vec<DomainUpdate> {
    let mut updates = Vec::new();
    for entry in entries {
        let message_id = format!("entry-{}", entry.ordinal.0);
        match decode_entry(entry) {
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
                let raw_input = serde_json::from_str::<serde_json::Value>(&call.arguments).ok();
                updates.push(DomainUpdate::ToolCall {
                    call_id: call.call_id,
                    kind: classify_tool_kind(&call.tool_name),
                    tool_name: call.tool_name,
                    status: ToolStatusIr::Pending,
                    raw_input,
                    terminal_command: None,
                });
            }
            EntryPayload::ToolResult(result) => {
                let raw_output = serde_json::to_value(result.as_ref()).ok();
                let child = result.child.clone();
                updates.push(DomainUpdate::ToolFinished {
                    call_id: result.call_id,
                    tool_name: result.tool_name,
                    status: status_from_execution_outcome(result.execution_outcome),
                    bounded_output: result.bounded_output,
                    output_file: result.output_file.map(|file| file.path),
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

pub fn plan_to_domain(entries: &[PlanEntry]) -> DomainUpdate {
    DomainUpdate::Plan {
        entries: entries.iter().map(plan_item_ir).collect(),
    }
}

pub struct DomainEventSink {
    tx: mpsc::UnboundedSender<DomainUpdate>,
    next_msg: AtomicU64,
    current_assistant_id: Mutex<Option<String>>,
    current_thought_id: Mutex<Option<String>>,
    compaction_seq: AtomicU64,
}

impl DomainEventSink {
    pub fn new(tx: mpsc::UnboundedSender<DomainUpdate>) -> Self {
        Self {
            tx,
            next_msg: AtomicU64::new(0),
            current_assistant_id: Mutex::new(None),
            current_thought_id: Mutex::new(None),
            compaction_seq: AtomicU64::new(0),
        }
    }

    fn active_id(&self, slot: &Mutex<Option<String>>, prefix: &str) -> String {
        let mut guard = slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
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
        let mut guard = slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(existing) = guard.take() {
            existing
        } else {
            let seq = self.next_msg.fetch_add(1, Ordering::Relaxed) + 1;
            format!("{prefix}-{seq}")
        }
    }

    fn send(&self, update: DomainUpdate) {
        let _ = self.tx.send(update);
    }
}

impl EventSink for DomainEventSink {
    fn emit(&self, event: SessionEvent) {
        match event {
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
                    .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
                self.send(DomainUpdate::AgentMessage { message_id, text });
            }
            SessionEvent::ToolCallStarted {
                call_id,
                tool_name,
                operation,
                ..
            } => {
                let terminal_command = (tool_name == "bash").then(|| operation.clone());
                self.send(DomainUpdate::ToolCall {
                    call_id,
                    kind: classify_tool_kind(&tool_name),
                    tool_name,
                    status: ToolStatusIr::InProgress,
                    raw_input: Some(serde_json::json!({ "operation": operation })),
                    terminal_command,
                });
            }
            SessionEvent::ToolProgress {
                call_id,
                output_tail,
            } => {
                self.send(DomainUpdate::ToolProgress {
                    call_id,
                    output_tail,
                });
            }
            SessionEvent::ToolResultStored {
                call_id,
                tool_name,
                outcome,
                bounded_output,
                output_file,
                ..
            } => {
                self.send(DomainUpdate::ToolFinished {
                    call_id,
                    tool_name,
                    status: status_from_tool_outcome(outcome),
                    bounded_output,
                    output_file,
                    raw_output: None,
                });
            }
            SessionEvent::PlanUpdated { entries } => {
                self.send(plan_to_domain(&entries));
            }
            SessionEvent::SystemNotice { message } => {
                self.send(DomainUpdate::Notice {
                    severity: NoticeSeverityIr::Info,
                    message,
                });
            }
            SessionEvent::Diagnostic { source, message } => {
                self.send(DomainUpdate::Notice {
                    severity: NoticeSeverityIr::Warning,
                    message: format!("[{source}] {message}"),
                });
            }
            SessionEvent::MemoryRebuildFailed { message } => {
                self.send(DomainUpdate::Notice {
                    severity: NoticeSeverityIr::Warning,
                    message,
                });
            }
            SessionEvent::CompactionFailed { message } => {
                self.send(DomainUpdate::Notice {
                    severity: NoticeSeverityIr::Error,
                    message,
                });
            }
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

pub fn encode_v1_update(
    update: DomainUpdate,
    options: &ReplayOptions,
    is_replay: bool,
) -> Vec<v1::schema::SessionUpdate> {
    match update {
        DomainUpdate::UserMessage { text, .. } => {
            vec![v1::schema::SessionUpdate::UserMessageChunk(
                v1::schema::ContentChunk::new(v1::schema::ContentBlock::Text(
                    v1::schema::TextContent::new(text),
                )),
            )]
        }
        DomainUpdate::AgentMessage { text, .. } => {
            if is_replay {
                vec![v1::schema::SessionUpdate::AgentMessageChunk(
                    v1::schema::ContentChunk::new(v1::schema::ContentBlock::Text(
                        v1::schema::TextContent::new(text),
                    )),
                )]
            } else {
                Vec::new()
            }
        }
        DomainUpdate::AgentMessageChunk { delta, .. } => {
            vec![v1::schema::SessionUpdate::AgentMessageChunk(
                v1::schema::ContentChunk::new(v1::schema::ContentBlock::Text(
                    v1::schema::TextContent::new(delta),
                )),
            )]
        }
        DomainUpdate::AgentThoughtChunk { delta, .. } => {
            vec![v1::schema::SessionUpdate::AgentThoughtChunk(
                v1::schema::ContentChunk::new(v1::schema::ContentBlock::Text(
                    v1::schema::TextContent::new(delta),
                )),
            )]
        }
        DomainUpdate::ToolCall {
            call_id,
            tool_name,
            kind,
            status,
            raw_input,
            ..
        } => {
            let mut tool_call = v1::schema::ToolCall::new(call_id, tool_name.clone())
                .name(tool_name)
                .kind(v1_tool_kind(kind))
                .status(v1_tool_status(status));
            if let Some(raw) = raw_input {
                tool_call = tool_call.raw_input(raw);
            }
            vec![v1::schema::SessionUpdate::ToolCall(tool_call)]
        }
        DomainUpdate::ToolProgress {
            call_id,
            output_tail,
        } => {
            vec![v1::schema::SessionUpdate::ToolCallUpdate(
                v1::schema::ToolCallUpdate::new(
                    call_id,
                    v1::schema::ToolCallUpdateFields::new().content(vec![
                        v1::schema::ToolCallContent::Content(v1::schema::Content::new(
                            v1::schema::ContentBlock::Text(v1::schema::TextContent::new(
                                output_tail,
                            )),
                        )),
                    ]),
                ),
            )]
        }
        DomainUpdate::ToolFinished {
            call_id,
            status,
            bounded_output,
            output_file,
            raw_output,
            ..
        } => {
            let mut fields = v1::schema::ToolCallUpdateFields::new().status(v1_tool_status(status));
            if let Some(text) = bounded_output.as_deref() {
                fields = fields.content(vec![v1::schema::ToolCallContent::Content(
                    v1::schema::Content::new(v1::schema::ContentBlock::Text(
                        v1::schema::TextContent::new(text),
                    )),
                )]);
            }
            if let Some(path) = output_file.as_deref() {
                fields = fields.locations(vec![v1::schema::ToolCallLocation::new(path)]);
            }
            if let Some(raw) = raw_output {
                fields = fields.raw_output(raw);
            }
            vec![v1::schema::SessionUpdate::ToolCallUpdate(
                v1::schema::ToolCallUpdate::new(call_id, fields),
            )]
        }
        DomainUpdate::Plan { entries } => {
            vec![v1::schema::SessionUpdate::Plan(v1::schema::Plan::new(
                entries.iter().map(v1_plan_entry).collect(),
            ))]
        }
        DomainUpdate::Notice { severity, message } if options.notices_supported => {
            let sev = match severity {
                NoticeSeverityIr::Info => v1::schema::NoticeSeverity::Info,
                NoticeSeverityIr::Warning => v1::schema::NoticeSeverity::Warning,
                NoticeSeverityIr::Error => v1::schema::NoticeSeverity::Error,
            };
            vec![v1::schema::SessionUpdate::Notice(v1::schema::Notice::new(
                sev, message,
            ))]
        }
        DomainUpdate::CompactionCompleted { id } if options.compaction_supported => {
            vec![v1::schema::SessionUpdate::CompactionUpdate(
                v1::schema::CompactionUpdate::new(id, v1::schema::CompactionStatus::Completed),
            )]
        }
        DomainUpdate::Usage(UsageSnapshot { used, size }) => {
            vec![v1::schema::SessionUpdate::UsageUpdate(
                v1::schema::UsageUpdate::new(used, size),
            )]
        }
        DomainUpdate::Notice { .. }
        | DomainUpdate::CompactionCompleted { .. }
        | DomainUpdate::SubagentUpdated { .. } => Vec::new(),
    }
}

pub fn encode_v2_update(update: DomainUpdate) -> Vec<v2::schema::SessionUpdate> {
    match update {
        DomainUpdate::UserMessage { message_id, text } => {
            vec![v2::schema::SessionUpdate::UserMessage(
                v2::schema::UserMessage::new(v2::schema::MessageId::new(message_id)).content(vec![
                    v2::schema::ContentBlock::Text(v2::schema::TextContent::new(text)),
                ]),
            )]
        }
        DomainUpdate::AgentMessage { message_id, text } => {
            vec![v2::schema::SessionUpdate::AgentMessage(
                v2::schema::AgentMessage::new(v2::schema::MessageId::new(message_id)).content(
                    vec![v2::schema::ContentBlock::Text(
                        v2::schema::TextContent::new(text),
                    )],
                ),
            )]
        }
        DomainUpdate::AgentMessageChunk { message_id, delta } => {
            vec![v2::schema::SessionUpdate::AgentMessageChunk(
                v2::schema::ContentChunk::new(
                    v2::schema::ContentBlock::Text(v2::schema::TextContent::new(delta)),
                    message_id,
                ),
            )]
        }
        DomainUpdate::AgentThoughtChunk { message_id, delta } => {
            vec![v2::schema::SessionUpdate::AgentThoughtChunk(
                v2::schema::ContentChunk::new(
                    v2::schema::ContentBlock::Text(v2::schema::TextContent::new(delta)),
                    message_id,
                ),
            )]
        }
        DomainUpdate::ToolCall {
            call_id,
            tool_name,
            kind,
            status,
            raw_input,
            terminal_command,
        } => {
            let mut tool_update = v2::schema::ToolCallUpdate::new(call_id.clone())
                .name(tool_name.clone())
                .title(tool_name)
                .kind(v2_tool_kind(kind))
                .status(v2_tool_status(status));
            if let Some(raw) = raw_input {
                tool_update = tool_update.raw_input(raw);
            }
            if let Some(command) = terminal_command {
                let terminal_id = v2::schema::TerminalId::new(call_id);
                tool_update = tool_update.content(vec![v2::schema::ToolCallContent::Terminal(
                    v2::schema::Terminal::new(terminal_id.clone()),
                )]);
                vec![
                    v2::schema::SessionUpdate::ToolCallUpdate(tool_update),
                    v2::schema::SessionUpdate::TerminalUpdate(
                        v2::schema::TerminalUpdate::new(terminal_id).command(command),
                    ),
                ]
            } else {
                vec![v2::schema::SessionUpdate::ToolCallUpdate(tool_update)]
            }
        }
        DomainUpdate::ToolProgress {
            call_id,
            output_tail,
        } => {
            vec![v2::schema::SessionUpdate::ToolCallContentChunk(
                v2::schema::ToolCallContentChunk::new(
                    call_id,
                    v2::schema::ContentBlock::Text(v2::schema::TextContent::new(output_tail)),
                ),
            )]
        }
        DomainUpdate::ToolFinished {
            call_id,
            tool_name,
            status,
            bounded_output,
            output_file,
            raw_output,
        } => {
            let mut tool_update =
                v2::schema::ToolCallUpdate::new(call_id.clone()).status(v2_tool_status(status));
            if let Some(text) = bounded_output.as_deref() {
                tool_update = tool_update.content(vec![v2::schema::ToolCallContent::Content(
                    Box::new(v2::schema::Content::new(v2::schema::ContentBlock::Text(
                        v2::schema::TextContent::new(text),
                    ))),
                )]);
            }
            if let Some(raw) = raw_output {
                tool_update = tool_update.raw_output(raw);
            } else if let Some(path) = output_file.as_deref() {
                tool_update = tool_update.raw_output(serde_json::json!({
                    "boundedOutput": bounded_output,
                    "outputFile": path,
                }));
            }
            let mut out = vec![v2::schema::SessionUpdate::ToolCallUpdate(tool_update)];
            if tool_name == "bash" {
                let exit_code = match status {
                    ToolStatusIr::Completed => Some(0),
                    ToolStatusIr::Failed => Some(1),
                    _ => None,
                };
                let mut terminal_update = v2::schema::TerminalUpdate::new(call_id);
                if let Some(text) = bounded_output.as_deref() {
                    let encoded = base64::engine::general_purpose::STANDARD.encode(text.as_bytes());
                    terminal_update =
                        terminal_update.output(v2::schema::TerminalOutput::new(encoded));
                }
                if let Some(code) = exit_code {
                    terminal_update = terminal_update
                        .exit_status(v2::schema::TerminalExitStatus::new().exit_code(code));
                }
                out.push(v2::schema::SessionUpdate::TerminalUpdate(terminal_update));
            }
            out
        }
        DomainUpdate::Plan { entries } => {
            vec![v2::schema::SessionUpdate::PlanUpdate(
                v2::schema::PlanUpdate::new(v2::schema::PlanUpdateContent::Items(
                    v2::schema::PlanItems::new(
                        SESSION_PLAN_ID,
                        entries.iter().map(v2_plan_entry).collect(),
                    ),
                )),
            )]
        }
        DomainUpdate::Notice { severity, message } => {
            let sev = match severity {
                NoticeSeverityIr::Info => v2::schema::NoticeSeverity::Info,
                NoticeSeverityIr::Warning => v2::schema::NoticeSeverity::Warning,
                NoticeSeverityIr::Error => v2::schema::NoticeSeverity::Error,
            };
            vec![v2::schema::SessionUpdate::Notice(v2::schema::Notice::new(
                sev, message,
            ))]
        }
        DomainUpdate::CompactionCompleted { id } => {
            vec![v2::schema::SessionUpdate::CompactionUpdate(
                v2::schema::CompactionUpdate::new(id, v2::schema::CompactionStatus::Completed),
            )]
        }
        DomainUpdate::SubagentUpdated {
            child_id,
            agent,
            state,
            label,
        } => {
            vec![v2::schema::SessionUpdate::SubagentUpdate(
                v2_subagent_update(&child_id, &agent, state, label.as_deref()),
            )]
        }
        DomainUpdate::Usage(UsageSnapshot { used, size }) => {
            vec![v2::schema::SessionUpdate::UsageUpdate(
                v2::schema::UsageUpdate::new(used, size),
            )]
        }
    }
}

fn classify_tool_kind(name: &str) -> ToolKindIr {
    match name {
        "read" => ToolKindIr::Read,
        "edit" | "write" => ToolKindIr::Edit,
        "bash" => ToolKindIr::Execute,
        "plan" | "ask" => ToolKindIr::Think,
        _ => ToolKindIr::Other,
    }
}

fn status_from_tool_outcome(outcome: ToolOutcome) -> ToolStatusIr {
    match outcome {
        ToolOutcome::Completed => ToolStatusIr::Completed,
        ToolOutcome::Running => ToolStatusIr::InProgress,
        ToolOutcome::Failed
        | ToolOutcome::Rejected
        | ToolOutcome::Interrupted
        | ToolOutcome::Unknown => ToolStatusIr::Failed,
    }
}

fn status_from_execution_outcome(outcome: ExecutionOutcome) -> ToolStatusIr {
    match outcome {
        ExecutionOutcome::Completed => ToolStatusIr::Completed,
        ExecutionOutcome::Running => ToolStatusIr::InProgress,
        ExecutionOutcome::Rejected | ExecutionOutcome::Failed | ExecutionOutcome::Unknown => {
            ToolStatusIr::Failed
        }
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

pub(crate) fn v1_tool_kind(kind: ToolKindIr) -> v1::schema::ToolKind {
    match kind {
        ToolKindIr::Read => v1::schema::ToolKind::Read,
        ToolKindIr::Edit => v1::schema::ToolKind::Edit,
        ToolKindIr::Execute => v1::schema::ToolKind::Execute,
        ToolKindIr::Think => v1::schema::ToolKind::Think,
        ToolKindIr::Other => v1::schema::ToolKind::Other,
    }
}

pub(crate) fn v2_tool_kind(kind: ToolKindIr) -> v2::schema::ToolKind {
    match kind {
        ToolKindIr::Read => v2::schema::ToolKind::Read,
        ToolKindIr::Edit => v2::schema::ToolKind::Edit,
        ToolKindIr::Execute => v2::schema::ToolKind::Execute,
        ToolKindIr::Think => v2::schema::ToolKind::Think,
        ToolKindIr::Other => v2::schema::ToolKind::Other,
    }
}

fn v1_tool_status(status: ToolStatusIr) -> v1::schema::ToolCallStatus {
    match status {
        ToolStatusIr::Pending => v1::schema::ToolCallStatus::Pending,
        ToolStatusIr::InProgress => v1::schema::ToolCallStatus::InProgress,
        ToolStatusIr::Completed => v1::schema::ToolCallStatus::Completed,
        ToolStatusIr::Failed => v1::schema::ToolCallStatus::Failed,
    }
}

fn v2_tool_status(status: ToolStatusIr) -> v2::schema::ToolCallStatus {
    match status {
        ToolStatusIr::Pending => v2::schema::ToolCallStatus::Pending,
        ToolStatusIr::InProgress => v2::schema::ToolCallStatus::InProgress,
        ToolStatusIr::Completed => v2::schema::ToolCallStatus::Completed,
        ToolStatusIr::Failed => v2::schema::ToolCallStatus::Failed,
    }
}

fn v1_plan_entry(entry: &PlanItemIr) -> v1::schema::PlanEntry {
    let priority = match entry.priority {
        PlanPriorityIr::High => v1::schema::PlanEntryPriority::High,
        PlanPriorityIr::Medium => v1::schema::PlanEntryPriority::Medium,
        PlanPriorityIr::Low => v1::schema::PlanEntryPriority::Low,
    };
    let status = match entry.status {
        PlanStatusIr::Pending => v1::schema::PlanEntryStatus::Pending,
        PlanStatusIr::InProgress => v1::schema::PlanEntryStatus::InProgress,
        PlanStatusIr::Completed => v1::schema::PlanEntryStatus::Completed,
    };
    v1::schema::PlanEntry::new(entry.content.clone(), priority, status)
}

fn v2_plan_entry(entry: &PlanItemIr) -> v2::schema::PlanEntry {
    let priority = match entry.priority {
        PlanPriorityIr::High => v2::schema::PlanEntryPriority::High,
        PlanPriorityIr::Medium => v2::schema::PlanEntryPriority::Medium,
        PlanPriorityIr::Low => v2::schema::PlanEntryPriority::Low,
    };
    let status = match entry.status {
        PlanStatusIr::Pending => v2::schema::PlanEntryStatus::Pending,
        PlanStatusIr::InProgress => v2::schema::PlanEntryStatus::InProgress,
        PlanStatusIr::Completed => v2::schema::PlanEntryStatus::Completed,
    };
    v2::schema::PlanEntry::new(entry.content.clone(), priority, status)
}

fn v2_subagent_update(
    child_id: &str,
    agent: &str,
    status: TaskState,
    label: Option<&str>,
) -> v2::schema::SubagentUpdate {
    let state = match status {
        TaskState::Running | TaskState::Queued => {
            v2::schema::StateUpdate::Running(v2::schema::RunningStateUpdate::new())
        }
        TaskState::Completed => v2::schema::StateUpdate::Idle(
            v2::schema::IdleStateUpdate::new().stop_reason(v2::schema::StopReason::EndTurn),
        ),
        TaskState::Interrupted => v2::schema::StateUpdate::Idle(
            v2::schema::IdleStateUpdate::new().stop_reason(v2::schema::StopReason::Cancelled),
        ),
        TaskState::Failed => v2::schema::StateUpdate::Idle(
            v2::schema::IdleStateUpdate::new()
                .stop_reason(v2::schema::StopReason::Error(v2::schema::ErrorStopReason::new())),
        ),
        TaskState::Unknown => v2::schema::StateUpdate::Idle(
            v2::schema::IdleStateUpdate::new().stop_reason(v2::schema::StopReason::EndTurn),
        ),
    };
    let mut update = v2::schema::SubagentUpdate::new(child_id.to_owned())
        .title(agent.to_owned())
        .state(state);
    if let Some(description) = label {
        update = update.description(description.to_owned());
    }
    update
}
