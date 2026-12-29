use agent_client_protocol::v2;
use base64::Engine;
use lh_core::api::session::TaskState;

use lh_core::api::tools::ToolImage;

use super::image_content::{ImageContent, omitted_images_note, shown_images};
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
                v2::schema::UserMessage::new(v2::schema::MessageId::new(message_id))
                    .content(vec![text_block(text)]),
            )]
        }
        DomainUpdate::AgentMessage { message_id, text } => {
            vec![v2::schema::SessionUpdate::AgentMessage(
                v2::schema::AgentMessage::new(v2::schema::MessageId::new(message_id))
                    .content(vec![text_block(text)]),
            )]
        }
        DomainUpdate::AgentMessageChunk { message_id, delta } => {
            vec![v2::schema::SessionUpdate::AgentMessageChunk(
                v2::schema::ContentChunk::new(text_block(delta), message_id),
            )]
        }
        DomainUpdate::AgentThoughtChunk { message_id, delta } => {
            vec![v2::schema::SessionUpdate::AgentThoughtChunk(
                v2::schema::ContentChunk::new(text_block(delta), message_id),
            )]
        }
        DomainUpdate::ToolCall {
            call_id,
            tool_name,
            title,
            kind,
            status,
            raw_input,
            terminal_command,
        } => with_terminal(
            v2::schema::ToolCallUpdate::new(call_id)
                .name(tool_name)
                .title(title)
                .kind(v2_tool_kind(kind))
                .status(v2_tool_status(status))
                .raw_input(raw_input),
            terminal_command,
        ),
        DomainUpdate::ToolProgress {
            call_id,
            tool_name,
            output_tail,
        } => vec![encode_v2_tool_progress(call_id, &tool_name, &output_tail)],
        DomainUpdate::ToolFinished {
            call_id,
            tool_name,
            status,
            exit_code,
            bounded_output,
            output_file,
            images,
            raw_output,
        } => {
            let terminal = (tool_name == "bash").then(|| {
                encode_v2_terminal_finished(&call_id, status, exit_code, bounded_output.as_deref())
            });
            std::iter::once(encode_v2_tool_finished(
                call_id,
                status,
                bounded_output.as_deref(),
                &images,
                output_file.as_deref(),
                raw_output,
            ))
            .chain(terminal)
            .collect()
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
        DomainUpdate::Notice { severity, message } => vec![encode_v2_notice(severity, message)],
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

fn encode_v2_tool_progress(
    call_id: String,
    tool_name: &str,
    output_tail: &str,
) -> v2::schema::SessionUpdate {
    if tool_name == "bash" {
        v2::schema::SessionUpdate::TerminalUpdate(terminal_showing(&call_id, output_tail))
    } else {
        v2::schema::SessionUpdate::ToolCallUpdate(
            v2::schema::ToolCallUpdate::new(call_id).content(tool_content(Some(output_tail), &[])),
        )
    }
}

fn text_block(text: impl Into<String>) -> v2::schema::ContentBlock {
    v2::schema::ContentBlock::Text(v2::schema::TextContent::new(text.into()))
}

fn image_block(image: ImageContent) -> v2::schema::ContentBlock {
    v2::schema::ContentBlock::Image(
        v2::schema::ImageContent::new(image.data, image.mime)
            .uri(image.uri)
            .meta(image.size),
    )
}

fn tool_content(text: Option<&str>, images: &[ToolImage]) -> Vec<v2::schema::ToolCallContent> {
    let shown = shown_images(images);
    text.map(text_block)
        .into_iter()
        .chain(shown.images.into_iter().map(image_block))
        .chain(omitted_images_note(shown.omitted).map(text_block))
        .map(|block| {
            v2::schema::ToolCallContent::Content(Box::new(v2::schema::Content::new(block)))
        })
        .collect()
}

fn encode_v2_notice(severity: NoticeSeverityIr, message: String) -> v2::schema::SessionUpdate {
    let sev = match severity {
        NoticeSeverityIr::Info => v2::schema::NoticeSeverity::Info,
        NoticeSeverityIr::Warning => v2::schema::NoticeSeverity::Warning,
        NoticeSeverityIr::Error => v2::schema::NoticeSeverity::Error,
    };
    v2::schema::SessionUpdate::Notice(v2::schema::Notice::new(sev, message))
}

fn with_terminal(
    tool_call: v2::schema::ToolCallUpdate,
    command: Option<String>,
) -> Vec<v2::schema::SessionUpdate> {
    let Some(command) = command else {
        return vec![v2::schema::SessionUpdate::ToolCallUpdate(tool_call)];
    };
    let terminal_id = v2::schema::TerminalId::new(tool_call.tool_call_id.to_string());
    let shown_terminal = v2::schema::Terminal::new(terminal_id.clone());
    vec![
        v2::schema::SessionUpdate::ToolCallUpdate(
            tool_call.content(vec![v2::schema::ToolCallContent::Terminal(shown_terminal)]),
        ),
        v2::schema::SessionUpdate::TerminalUpdate(
            v2::schema::TerminalUpdate::new(terminal_id).command(command),
        ),
    ]
}

fn encode_v2_tool_finished(
    call_id: String,
    status: ToolStatusIr,
    bounded_output: Option<&str>,
    images: &[ToolImage],
    output_file: Option<&str>,
    raw_output: Option<serde_json::Value>,
) -> v2::schema::SessionUpdate {
    let mut tool_update = v2::schema::ToolCallUpdate::new(call_id).status(v2_tool_status(status));
    let content = tool_content(bounded_output, images);
    if !content.is_empty() {
        tool_update = tool_update.content(content);
    }
    if let Some(raw) = raw_output {
        tool_update = tool_update.raw_output(raw);
    } else if let Some(path) = output_file {
        tool_update = tool_update.raw_output(serde_json::json!({
            "boundedOutput": bounded_output,
            "outputFile": path,
        }));
    }
    v2::schema::SessionUpdate::ToolCallUpdate(tool_update)
}

fn terminal_showing(call_id: &str, output: &str) -> v2::schema::TerminalUpdate {
    let encoded = base64::engine::general_purpose::STANDARD.encode(output);
    v2::schema::TerminalUpdate::new(call_id.to_owned())
        .output(v2::schema::TerminalOutput::new(encoded))
}

fn encode_v2_terminal_finished(
    call_id: &str,
    status: ToolStatusIr,
    exit_code: Option<i32>,
    bounded_output: Option<&str>,
) -> v2::schema::SessionUpdate {
    let mut terminal_update = bounded_output.map_or_else(
        || v2::schema::TerminalUpdate::new(call_id.to_owned()),
        |text| terminal_showing(call_id, text),
    );
    if matches!(status, ToolStatusIr::Completed | ToolStatusIr::Failed) {
        terminal_update = terminal_update
            .exit_status(v2::schema::TerminalExitStatus::new().exit_code(exit_code.map(i64::from)));
    }
    v2::schema::SessionUpdate::TerminalUpdate(terminal_update)
}

pub(crate) fn v2_tool_kind(kind: ToolKindIr) -> v2::schema::ToolKind {
    match kind {
        ToolKindIr::Read => v2::schema::ToolKind::Read,
        ToolKindIr::Edit => v2::schema::ToolKind::Edit,
        ToolKindIr::Search => v2::schema::ToolKind::Search,
        ToolKindIr::Execute => v2::schema::ToolKind::Execute,
        ToolKindIr::Think => v2::schema::ToolKind::Think,
        ToolKindIr::Fetch => v2::schema::ToolKind::Fetch,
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
