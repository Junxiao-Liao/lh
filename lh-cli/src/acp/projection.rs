use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
};

use agent_client_protocol::{v1, v2};
use lh_core::{
    EntryKind, EventSink, ExecutionOutcome, MessageEntry, PlanEntry, PlanEntryPriority,
    PlanEntryStatus, SessionEvent, TaskState, ToolCall, ToolOutcome, ToolResult,
    payload_subtask_report, render_subtask_report,
};

use super::capabilities::SESSION_PLAN_ID;

#[derive(Clone, Debug)]
pub struct ReplayOptions {
    pub notices_supported: bool,
    pub compaction_supported: bool,
}

pub fn project_entries_v1(entries: &[MessageEntry]) -> Vec<v1::schema::SessionUpdate> {
    let mut updates = Vec::new();
    for entry in entries {
        match entry.kind {
            EntryKind::UserMessage => {
                if let Ok(text) = serde_json::from_str::<String>(&entry.payload) {
                    updates.push(v1::schema::SessionUpdate::UserMessageChunk(
                        v1::schema::ContentChunk::new(v1::schema::ContentBlock::Text(
                            v1::schema::TextContent::new(text),
                        )),
                    ));
                }
            }
            EntryKind::AssistantMessage => {
                if let Ok(text) = serde_json::from_str::<String>(&entry.payload) {
                    updates.push(v1::schema::SessionUpdate::AgentMessageChunk(
                        v1::schema::ContentChunk::new(v1::schema::ContentBlock::Text(
                            v1::schema::TextContent::new(text),
                        )),
                    ));
                }
            }
            EntryKind::ToolCall => {
                if let Ok(call) = serde_json::from_str::<ToolCall>(&entry.payload) {
                    let mut tool_call = v1::schema::ToolCall::new(call.call_id, call.tool_name.clone())
                        .name(call.tool_name.clone())
                        .kind(v1_tool_kind(&call.tool_name))
                        .status(v1::schema::ToolCallStatus::Pending);
                    if let Ok(raw_input) = serde_json::from_str::<serde_json::Value>(&call.arguments)
                    {
                        tool_call = tool_call.raw_input(raw_input);
                    }
                    updates.push(v1::schema::SessionUpdate::ToolCall(tool_call));
                }
            }
            EntryKind::ToolResult => {
                if let Ok(result) = serde_json::from_str::<ToolResult>(&entry.payload) {
                    let status = v1_tool_status_from_outcome(result.execution_outcome);
                    let content = result.bounded_output.as_deref().map(|text| {
                        vec![v1::schema::ToolCallContent::Content(v1::schema::Content::new(
                            v1::schema::ContentBlock::Text(v1::schema::TextContent::new(text)),
                        ))]
                    });
                    let mut fields = v1::schema::ToolCallUpdateFields::new().status(status);
                    if let Some(content) = content {
                        fields = fields.content(content);
                    }
                    if let Ok(raw) = serde_json::to_value(&result) {
                        fields = fields.raw_output(raw);
                    }
                    updates.push(v1::schema::SessionUpdate::ToolCallUpdate(
                        v1::schema::ToolCallUpdate::new(result.call_id, fields),
                    ));
                }
            }
            EntryKind::SubtaskReport => {
                if let Ok(report) = payload_subtask_report(&entry.payload) {
                    let text = render_subtask_report(&report);
                    updates.push(v1::schema::SessionUpdate::AgentMessageChunk(
                        v1::schema::ContentChunk::new(v1::schema::ContentBlock::Text(
                            v1::schema::TextContent::new(text),
                        )),
                    ));
                }
            }
            _ => {}
        }
    }
    updates
}

pub fn project_entries_v2(entries: &[MessageEntry]) -> Vec<v2::schema::SessionUpdate> {
    let mut updates = Vec::new();
    for entry in entries {
        match entry.kind {
            EntryKind::UserMessage => {
                if let Ok(text) = serde_json::from_str::<String>(&entry.payload) {
                    let message_id = v2::schema::MessageId::new(format!("entry-{}", entry.ordinal.0));
                    updates.push(v2::schema::SessionUpdate::UserMessage(
                        v2::schema::UserMessage::new(message_id).content(vec![
                            v2::schema::ContentBlock::Text(v2::schema::TextContent::new(text)),
                        ]),
                    ));
                }
            }
            EntryKind::AssistantMessage => {
                if let Ok(text) = serde_json::from_str::<String>(&entry.payload) {
                    let message_id = v2::schema::MessageId::new(format!("entry-{}", entry.ordinal.0));
                    updates.push(v2::schema::SessionUpdate::AgentMessage(
                        v2::schema::AgentMessage::new(message_id).content(vec![
                            v2::schema::ContentBlock::Text(v2::schema::TextContent::new(text)),
                        ]),
                    ));
                }
            }
            EntryKind::ToolCall => {
                if let Ok(call) = serde_json::from_str::<ToolCall>(&entry.payload) {
                    let mut tool_call = v2::schema::ToolCallUpdate::new(call.call_id)
                        .name(call.tool_name.clone())
                        .title(call.tool_name.clone())
                        .kind(v2_tool_kind(&call.tool_name))
                        .status(v2::schema::ToolCallStatus::Pending);
                    if let Ok(raw_input) = serde_json::from_str::<serde_json::Value>(&call.arguments)
                    {
                        tool_call = tool_call.raw_input(raw_input);
                    }
                    updates.push(v2::schema::SessionUpdate::ToolCallUpdate(tool_call));
                }
            }
            EntryKind::ToolResult => {
                if let Ok(result) = serde_json::from_str::<ToolResult>(&entry.payload) {
                    let status = v2_tool_status_from_outcome(result.execution_outcome);
                    let mut tool_call = v2::schema::ToolCallUpdate::new(result.call_id.clone())
                        .status(status);
                    if let Some(text) = result.bounded_output.as_deref() {
                        tool_call = tool_call.content(vec![v2::schema::ToolCallContent::Content(
                            Box::new(v2::schema::Content::new(v2::schema::ContentBlock::Text(
                                v2::schema::TextContent::new(text),
                            ))),
                        )]);
                    }
                    if let Ok(raw) = serde_json::to_value(&result) {
                        tool_call = tool_call.raw_output(raw);
                    }
                    updates.push(v2::schema::SessionUpdate::ToolCallUpdate(tool_call));
                    if let Some(child) = result.child {
                        updates.push(v2::schema::SessionUpdate::SubagentUpdate(
                            v2_subagent_update(
                                child.child_id.as_str(),
                                &child.agent,
                                child.status,
                                None,
                            ),
                        ));
                    }
                }
            }
            EntryKind::SubtaskReport => {
                if let Ok(report) = payload_subtask_report(&entry.payload) {
                    updates.push(v2::schema::SessionUpdate::SubagentUpdate(
                        v2_subagent_update(
                            report.child_id.as_str(),
                            &report.agent,
                            report.status,
                            None,
                        ),
                    ));
                }
            }
            _ => {}
        }
    }
    updates
}

pub enum AcpUpdateTarget {
    V1 {
        tx: tokio::sync::mpsc::UnboundedSender<v1::schema::SessionUpdate>,
        options: ReplayOptions,
    },
    V2 {
        tx: tokio::sync::mpsc::UnboundedSender<v2::schema::SessionUpdate>,
    },
}

pub struct AcpEventSink {
    target: AcpUpdateTarget,
    next_msg: AtomicU64,
    current_assistant_id: Mutex<Option<String>>,
    current_thought_id: Mutex<Option<String>>,
    compaction_seq: AtomicU64,
}

impl AcpEventSink {
    pub fn new(target: AcpUpdateTarget) -> Self {
        Self {
            target,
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

    fn send_v1(&self, update: v1::schema::SessionUpdate) {
        if let AcpUpdateTarget::V1 { tx, .. } = &self.target {
            let _ = tx.send(update);
        }
    }

    fn send_v2(&self, update: v2::schema::SessionUpdate) {
        if let AcpUpdateTarget::V2 { tx } = &self.target {
            let _ = tx.send(update);
        }
    }
}

impl EventSink for AcpEventSink {
    fn emit(&self, event: SessionEvent) {
        match (&self.target, event) {
            (AcpUpdateTarget::V1 { .. }, SessionEvent::AssistantTextDelta { delta }) => {
                self.send_v1(v1::schema::SessionUpdate::AgentMessageChunk(
                    v1::schema::ContentChunk::new(v1::schema::ContentBlock::Text(
                        v1::schema::TextContent::new(delta),
                    )),
                ));
            }
            (AcpUpdateTarget::V2 { .. }, SessionEvent::AssistantTextDelta { delta }) => {
                let message_id = self.active_id(&self.current_assistant_id, "agent-msg");
                self.send_v2(v2::schema::SessionUpdate::AgentMessageChunk(
                    v2::schema::ContentChunk::new(
                        v2::schema::ContentBlock::Text(v2::schema::TextContent::new(delta)),
                        message_id,
                    ),
                ));
            }
            (AcpUpdateTarget::V1 { .. }, SessionEvent::AssistantThinkingDelta { delta }) => {
                self.send_v1(v1::schema::SessionUpdate::AgentThoughtChunk(
                    v1::schema::ContentChunk::new(v1::schema::ContentBlock::Text(
                        v1::schema::TextContent::new(delta),
                    )),
                ));
            }
            (AcpUpdateTarget::V2 { .. }, SessionEvent::AssistantThinkingDelta { delta }) => {
                let message_id = self.active_id(&self.current_thought_id, "agent-thought");
                self.send_v2(v2::schema::SessionUpdate::AgentThoughtChunk(
                    v2::schema::ContentChunk::new(
                        v2::schema::ContentBlock::Text(v2::schema::TextContent::new(delta)),
                        message_id,
                    ),
                ));
            }
            (AcpUpdateTarget::V2 { .. }, SessionEvent::AssistantMessage { text, .. }) => {
                let message_id = self.take_or_alloc_id(&self.current_assistant_id, "agent-msg");
                *self
                    .current_thought_id
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
                self.send_v2(v2::schema::SessionUpdate::AgentMessage(
                    v2::schema::AgentMessage::new(message_id).content(vec![
                        v2::schema::ContentBlock::Text(v2::schema::TextContent::new(text)),
                    ]),
                ));
            }
            (
                AcpUpdateTarget::V1 { .. },
                SessionEvent::ToolCallStarted {
                    call_id,
                    tool_name,
                    operation,
                    ..
                },
            ) => {
                self.send_v1(v1::schema::SessionUpdate::ToolCall(
                    v1::schema::ToolCall::new(call_id, tool_name.clone())
                        .name(tool_name.clone())
                        .kind(v1_tool_kind(&tool_name))
                        .status(v1::schema::ToolCallStatus::InProgress)
                        .raw_input(serde_json::json!({ "operation": operation })),
                ));
            }
            (
                AcpUpdateTarget::V2 { .. },
                SessionEvent::ToolCallStarted {
                    call_id,
                    tool_name,
                    operation,
                    ..
                },
            ) => {
                let terminal_id = v2::schema::TerminalId::new(call_id.clone());
                let mut update = v2::schema::ToolCallUpdate::new(call_id.clone())
                    .name(tool_name.clone())
                    .title(tool_name.clone())
                    .kind(v2_tool_kind(&tool_name))
                    .status(v2::schema::ToolCallStatus::InProgress)
                    .raw_input(serde_json::json!({ "operation": operation }));
                if tool_name == "bash" {
                    update = update.content(vec![v2::schema::ToolCallContent::Terminal(
                        v2::schema::Terminal::new(terminal_id.clone()),
                    )]);
                    self.send_v2(v2::schema::SessionUpdate::ToolCallUpdate(update));
                    self.send_v2(v2::schema::SessionUpdate::TerminalUpdate(
                        v2::schema::TerminalUpdate::new(terminal_id).command(operation),
                    ));
                } else {
                    self.send_v2(v2::schema::SessionUpdate::ToolCallUpdate(update));
                }
            }
            (
                AcpUpdateTarget::V1 { .. },
                SessionEvent::ToolProgress {
                    call_id,
                    output_tail,
                },
            ) => {
                self.send_v1(v1::schema::SessionUpdate::ToolCallUpdate(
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
                ));
            }
            (
                AcpUpdateTarget::V2 { .. },
                SessionEvent::ToolProgress {
                    call_id,
                    output_tail,
                },
            ) => {
                self.send_v2(v2::schema::SessionUpdate::ToolCallContentChunk(
                    v2::schema::ToolCallContentChunk::new(
                        call_id,
                        v2::schema::ContentBlock::Text(v2::schema::TextContent::new(output_tail)),
                    ),
                ));
            }
            (
                AcpUpdateTarget::V1 { .. },
                SessionEvent::ToolResultStored {
                    call_id,
                    outcome,
                    bounded_output,
                    output_file,
                    ..
                },
            ) => {
                let mut fields =
                    v1::schema::ToolCallUpdateFields::new().status(v1_tool_status(outcome));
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
                self.send_v1(v1::schema::SessionUpdate::ToolCallUpdate(
                    v1::schema::ToolCallUpdate::new(call_id, fields),
                ));
            }
            (
                AcpUpdateTarget::V2 { .. },
                SessionEvent::ToolResultStored {
                    call_id,
                    tool_name,
                    outcome,
                    bounded_output,
                    output_file,
                    ..
                },
            ) => {
                let status = v2_tool_status(outcome);
                let mut update = v2::schema::ToolCallUpdate::new(call_id.clone()).status(status);
                if let Some(text) = bounded_output.as_deref() {
                    update = update.content(vec![v2::schema::ToolCallContent::Content(
                        Box::new(v2::schema::Content::new(v2::schema::ContentBlock::Text(
                            v2::schema::TextContent::new(text),
                        ))),
                    )]);
                }
                if let Some(path) = output_file.as_deref() {
                    update = update.raw_output(serde_json::json!({
                        "boundedOutput": bounded_output,
                        "outputFile": path,
                    }));
                }
                self.send_v2(v2::schema::SessionUpdate::ToolCallUpdate(update));
                if tool_name == "bash" {
                    let exit_code = match outcome {
                        ToolOutcome::Completed => Some(0),
                        ToolOutcome::Failed => Some(1),
                        _ => None,
                    };
                    let mut terminal_update = v2::schema::TerminalUpdate::new(call_id);
                    if let Some(text) = bounded_output.as_deref() {
                        terminal_update = terminal_update.output(
                            v2::schema::TerminalOutput::new(encode_base64(text.as_bytes())),
                        );
                    }
                    if let Some(code) = exit_code {
                        terminal_update = terminal_update.exit_status(
                            v2::schema::TerminalExitStatus::new().exit_code(code),
                        );
                    }
                    self.send_v2(v2::schema::SessionUpdate::TerminalUpdate(terminal_update));
                }
            }
            (AcpUpdateTarget::V1 { .. }, SessionEvent::PlanUpdated { entries }) => {
                self.send_v1(v1::schema::SessionUpdate::Plan(v1::schema::Plan::new(
                    entries.iter().map(v1_plan_entry).collect(),
                )));
            }
            (AcpUpdateTarget::V2 { .. }, SessionEvent::PlanUpdated { entries }) => {
                self.send_v2(v2::schema::SessionUpdate::PlanUpdate(
                    v2::schema::PlanUpdate::new(v2::schema::PlanUpdateContent::Items(
                        v2::schema::PlanItems::new(
                            SESSION_PLAN_ID,
                            entries.iter().map(v2_plan_entry).collect(),
                        ),
                    )),
                ));
            }
            (AcpUpdateTarget::V1 { options, .. }, SessionEvent::SystemNotice { message })
                if options.notices_supported =>
            {
                self.send_v1(v1::schema::SessionUpdate::Notice(
                    v1::schema::Notice::new(v1::schema::NoticeSeverity::Info, message),
                ));
            }
            (AcpUpdateTarget::V2 { .. }, SessionEvent::SystemNotice { message }) => {
                self.send_v2(v2::schema::SessionUpdate::Notice(
                    v2::schema::Notice::new(v2::schema::NoticeSeverity::Info, message),
                ));
            }
            (AcpUpdateTarget::V1 { options, .. }, SessionEvent::MemoryRebuildFailed { message })
                if options.notices_supported =>
            {
                self.send_v1(v1::schema::SessionUpdate::Notice(
                    v1::schema::Notice::new(v1::schema::NoticeSeverity::Warning, message),
                ));
            }
            (AcpUpdateTarget::V2 { .. }, SessionEvent::MemoryRebuildFailed { message }) => {
                self.send_v2(v2::schema::SessionUpdate::Notice(
                    v2::schema::Notice::new(v2::schema::NoticeSeverity::Warning, message),
                ));
            }
            (AcpUpdateTarget::V1 { options, .. }, SessionEvent::CompactionCompleted { .. })
                if options.compaction_supported =>
            {
                let id = self.compaction_seq.fetch_add(1, Ordering::Relaxed) + 1;
                self.send_v1(v1::schema::SessionUpdate::CompactionUpdate(
                    v1::schema::CompactionUpdate::new(
                        format!("compaction-{id}"),
                        v1::schema::CompactionStatus::Completed,
                    ),
                ));
            }
            (AcpUpdateTarget::V2 { .. }, SessionEvent::CompactionCompleted { .. }) => {
                let id = self.compaction_seq.fetch_add(1, Ordering::Relaxed) + 1;
                self.send_v2(v2::schema::SessionUpdate::CompactionUpdate(
                    v2::schema::CompactionUpdate::new(
                        format!("compaction-{id}"),
                        v2::schema::CompactionStatus::Completed,
                    ),
                ));
            }
            (AcpUpdateTarget::V2 { .. }, SessionEvent::ChildStarted { child })
            | (AcpUpdateTarget::V2 { .. }, SessionEvent::ChildUpdated { child })
            | (AcpUpdateTarget::V2 { .. }, SessionEvent::ChildCompleted { child, .. }) => {
                self.send_v2(v2::schema::SessionUpdate::SubagentUpdate(
                    v2_subagent_update(
                        child.child_id.as_str(),
                        &child.agent,
                        child.state,
                        Some(&child.label),
                    ),
                ));
            }
            _ => {}
        }
    }
}

pub fn v1_usage_update(used: u64, size: u64) -> v1::schema::SessionUpdate {
    v1::schema::SessionUpdate::UsageUpdate(v1::schema::UsageUpdate::new(used, size))
}

pub fn v2_usage_update(used: u64, size: u64) -> v2::schema::SessionUpdate {
    v2::schema::SessionUpdate::UsageUpdate(v2::schema::UsageUpdate::new(used, size))
}

fn v1_tool_kind(name: &str) -> v1::schema::ToolKind {
    match name {
        "read" => v1::schema::ToolKind::Read,
        "edit" | "write" => v1::schema::ToolKind::Edit,
        "bash" => v1::schema::ToolKind::Execute,
        "plan" | "ask" => v1::schema::ToolKind::Think,
        _ => v1::schema::ToolKind::Other,
    }
}

fn v2_tool_kind(name: &str) -> v2::schema::ToolKind {
    match name {
        "read" => v2::schema::ToolKind::Read,
        "edit" | "write" => v2::schema::ToolKind::Edit,
        "bash" => v2::schema::ToolKind::Execute,
        "plan" | "ask" => v2::schema::ToolKind::Think,
        _ => v2::schema::ToolKind::Other,
    }
}

fn v1_tool_status(outcome: ToolOutcome) -> v1::schema::ToolCallStatus {
    match outcome {
        ToolOutcome::Completed => v1::schema::ToolCallStatus::Completed,
        ToolOutcome::Running => v1::schema::ToolCallStatus::InProgress,
        ToolOutcome::Failed
        | ToolOutcome::Rejected
        | ToolOutcome::Interrupted
        | ToolOutcome::Unknown => v1::schema::ToolCallStatus::Failed,
    }
}

fn v2_tool_status(outcome: ToolOutcome) -> v2::schema::ToolCallStatus {
    match outcome {
        ToolOutcome::Completed => v2::schema::ToolCallStatus::Completed,
        ToolOutcome::Running => v2::schema::ToolCallStatus::InProgress,
        ToolOutcome::Failed
        | ToolOutcome::Rejected
        | ToolOutcome::Interrupted
        | ToolOutcome::Unknown => v2::schema::ToolCallStatus::Failed,
    }
}

fn v1_tool_status_from_outcome(outcome: ExecutionOutcome) -> v1::schema::ToolCallStatus {
    match outcome {
        ExecutionOutcome::Completed => v1::schema::ToolCallStatus::Completed,
        ExecutionOutcome::Running => v1::schema::ToolCallStatus::InProgress,
        ExecutionOutcome::Rejected | ExecutionOutcome::Failed | ExecutionOutcome::Unknown => {
            v1::schema::ToolCallStatus::Failed
        }
    }
}

fn v2_tool_status_from_outcome(outcome: ExecutionOutcome) -> v2::schema::ToolCallStatus {
    match outcome {
        ExecutionOutcome::Completed => v2::schema::ToolCallStatus::Completed,
        ExecutionOutcome::Running => v2::schema::ToolCallStatus::InProgress,
        ExecutionOutcome::Rejected | ExecutionOutcome::Failed | ExecutionOutcome::Unknown => {
            v2::schema::ToolCallStatus::Failed
        }
    }
}

fn v1_plan_entry(entry: &PlanEntry) -> v1::schema::PlanEntry {
    let priority = match entry.priority {
        PlanEntryPriority::High => v1::schema::PlanEntryPriority::High,
        PlanEntryPriority::Medium => v1::schema::PlanEntryPriority::Medium,
        PlanEntryPriority::Low => v1::schema::PlanEntryPriority::Low,
    };
    let status = match entry.status {
        PlanEntryStatus::Pending => v1::schema::PlanEntryStatus::Pending,
        PlanEntryStatus::InProgress => v1::schema::PlanEntryStatus::InProgress,
        PlanEntryStatus::Completed => v1::schema::PlanEntryStatus::Completed,
    };
    v1::schema::PlanEntry::new(entry.content.clone(), priority, status)
}

fn v2_plan_entry(entry: &PlanEntry) -> v2::schema::PlanEntry {
    let priority = match entry.priority {
        PlanEntryPriority::High => v2::schema::PlanEntryPriority::High,
        PlanEntryPriority::Medium => v2::schema::PlanEntryPriority::Medium,
        PlanEntryPriority::Low => v2::schema::PlanEntryPriority::Low,
    };
    let status = match entry.status {
        PlanEntryStatus::Pending => v2::schema::PlanEntryStatus::Pending,
        PlanEntryStatus::InProgress => v2::schema::PlanEntryStatus::InProgress,
        PlanEntryStatus::Completed => v2::schema::PlanEntryStatus::Completed,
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
        TaskState::Completed => {
            v2::schema::StateUpdate::Idle(
                v2::schema::IdleStateUpdate::new().stop_reason(v2::schema::StopReason::EndTurn),
            )
        }
        TaskState::Interrupted => {
            v2::schema::StateUpdate::Idle(
                v2::schema::IdleStateUpdate::new().stop_reason(v2::schema::StopReason::Cancelled),
            )
        }
        TaskState::Failed | TaskState::Unknown => {
            v2::schema::StateUpdate::Idle(
                v2::schema::IdleStateUpdate::new().stop_reason(v2::schema::StopReason::EndTurn),
            )
        }
    };
    let mut update = v2::schema::SubagentUpdate::new(child_id.to_owned())
        .title(agent.to_owned())
        .state(state);
    if let Some(description) = label {
        update = update.description(description.to_owned());
    }
    update
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_base64_for_terminal_output() {
        assert_eq!(encode_base64(b"hello\n"), "aGVsbG8K");
        assert_eq!(encode_base64(b""), "");
    }
}
