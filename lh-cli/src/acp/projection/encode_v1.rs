use agent_client_protocol::v1;

use super::ReplayOptions;
use crate::acp::domain::{
    DomainUpdate, NoticeSeverityIr, PlanItemIr, PlanPriorityIr, PlanStatusIr, ToolKindIr,
    ToolStatusIr, UsageSnapshot,
};

pub(crate) fn encode_v1_update(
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
        } => vec![v1::schema::SessionUpdate::ToolCallUpdate(
            v1::schema::ToolCallUpdate::new(
                call_id,
                v1::schema::ToolCallUpdateFields::new().content(vec![
                    v1::schema::ToolCallContent::Content(v1::schema::Content::new(
                        v1::schema::ContentBlock::Text(v1::schema::TextContent::new(output_tail)),
                    )),
                ]),
            ),
        )],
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

pub(crate) fn v1_tool_kind(kind: ToolKindIr) -> v1::schema::ToolKind {
    match kind {
        ToolKindIr::Read => v1::schema::ToolKind::Read,
        ToolKindIr::Edit => v1::schema::ToolKind::Edit,
        ToolKindIr::Execute => v1::schema::ToolKind::Execute,
        ToolKindIr::Think => v1::schema::ToolKind::Think,
        ToolKindIr::Other => v1::schema::ToolKind::Other,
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
