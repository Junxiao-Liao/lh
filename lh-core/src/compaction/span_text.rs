use super::summary::decode_summary;
use crate::agents::payload_subtask_report;
use crate::project_state::ProjectStatePaths;
use crate::prompts::prompt_text;
use crate::{
    entry_tree::{EntryKind, MessageEntry, entry_text, payload_partial_assistant},
    tools::results::{payload_tool_call, payload_tool_result, render_tool_result},
};

const TRUNCATED_OUTPUT: &str = include_str!("../../prompts/compaction/truncated_output.md");

const RESULT_CHAR_LIMIT: usize = 2000;

fn truncate(text: &str) -> String {
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(RESULT_CHAR_LIMIT).collect();
    if chars.next().is_some() {
        format!("{head}\n{}", prompt_text(TRUNCATED_OUTPUT))
    } else {
        head
    }
}

pub(crate) fn summarize_input(entries: &[MessageEntry], project: &ProjectStatePaths) -> String {
    let mut lines = Vec::new();
    for entry in entries {
        match entry.kind {
            EntryKind::UserMessage => {
                if let Ok(text) = entry_text(entry) {
                    lines.push(format!("[User]: {text}"));
                }
            }
            EntryKind::AssistantMessage => {
                if let Ok(text) = entry_text(entry) {
                    lines.push(format!("[Assistant]: {text}"));
                }
            }
            EntryKind::PartialAssistant => {
                if let Ok(partial) = payload_partial_assistant(&entry.payload)
                    && !partial.text.trim().is_empty()
                {
                    lines.push(format!("[Assistant (interrupted)]: {}", partial.text));
                }
            }
            EntryKind::ToolCall => {
                if let Ok(call) = payload_tool_call(&entry.payload) {
                    lines.push(format!(
                        "[Tool call {}]: {}",
                        call.tool_name,
                        truncate(&call.arguments)
                    ));
                }
            }
            EntryKind::ToolResult => {
                if let Ok(result) = payload_tool_result(&entry.payload)
                    .map(|result| result.with_output_file_resolved_in(project))
                {
                    lines.push(format!(
                        "[Tool result {}]: {}",
                        result.tool_name,
                        truncate(&render_tool_result(&result))
                    ));
                }
            }
            EntryKind::CompactionSummary => {
                if let Ok(payload) = decode_summary(&entry.payload) {
                    lines.push(format!(
                        "[Earlier compaction summary of records {}..={}]: {}",
                        payload.covered_start, payload.covered_end, payload.summary
                    ));
                }
            }
            EntryKind::SubtaskReport => {
                if let Ok(report) = payload_subtask_report(&entry.payload) {
                    lines.push(format!(
                        "[Subtask {} ({})]: {}\n{}",
                        report.agent,
                        report.status.as_str(),
                        truncate(&report.task),
                        truncate(&report.report)
                    ));
                }
            }
            EntryKind::TurnBoundary | EntryKind::AssistantReasoning => {}
        }
    }
    lines.join("\n\n")
}
