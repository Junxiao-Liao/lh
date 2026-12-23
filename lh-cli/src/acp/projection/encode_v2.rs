use agent_client_protocol::v2;
use base64::Engine;
use lh_core::api::session::TaskState;

use crate::acp::{
    capabilities::SESSION_PLAN_ID,
    domain::{
        DomainUpdate, NoticeSeverityIr, PlanItemIr, PlanPriorityIr, PlanStatusIr, ToolKindIr,
        ToolStatusIr, UsageSnapshot,
    },
};

pub(crate) fn encode_v2_update(update: DomainUpdate) -> Vec<v2::schema::SessionUpdate> {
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
        } => vec![v2::schema::SessionUpdate::ToolCallContentChunk(
            v2::schema::ToolCallContentChunk::new(
                call_id,
                v2::schema::ContentBlock::Text(v2::schema::TextContent::new(output_tail)),
            ),
        )],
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
        } => vec![v2::schema::SessionUpdate::SubagentUpdate(
            v2_subagent_update(&child_id, &agent, state, label.as_deref()),
        )],
        DomainUpdate::Usage(UsageSnapshot { used, size }) => {
            vec![v2::schema::SessionUpdate::UsageUpdate(
                v2::schema::UsageUpdate::new(used, size),
            )]
        }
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

fn v2_tool_status(status: ToolStatusIr) -> v2::schema::ToolCallStatus {
    match status {
        ToolStatusIr::Pending => v2::schema::ToolCallStatus::Pending,
        ToolStatusIr::InProgress => v2::schema::ToolCallStatus::InProgress,
        ToolStatusIr::Completed => v2::schema::ToolCallStatus::Completed,
        ToolStatusIr::Failed => v2::schema::ToolCallStatus::Failed,
    }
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
        TaskState::Failed => {
            v2::schema::StateUpdate::Idle(v2::schema::IdleStateUpdate::new().stop_reason(
                v2::schema::StopReason::Error(v2::schema::ErrorStopReason::new()),
            ))
        }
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
