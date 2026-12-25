mod flatten;

use std::collections::HashMap;

use lh_core::api::agents::{payload_subtask_report, render_subtask_report};
use lh_core::api::models::{ReasoningBlock, ToolCall};
use lh_core::api::project_state::ProjectStatePaths;
use lh_core::api::session::{
    EntryKind, MessageEntry, SessionNotice, TaskState, ToolOutcome, payload_partial_assistant,
    session_notice,
};
use lh_core::api::tools::ToolResult;
use rust_i18n::t;
use serde::Deserialize;

pub use self::flatten::flatten_visible;
use crate::{
    transcript::summarize_tool,
    tree::{
        strings::{
            COMPACTED, COMPACTED_ENTRIES, REWIND_INCOMPLETE_TOOL_REASON,
            REWIND_INTERMEDIATE_REASON, SUMMARY_SUBTASK_FALLBACK, SUMMARY_TOOL_RESULT_FALLBACK,
            SUMMARY_TURN_BOUNDARY,
        },
        types::{RewindAction, TreeNode, TreeRowKind},
    },
};

#[derive(Deserialize)]
struct CompactionSummaryPayload {
    summary: String,
    covered_start: i64,
    covered_end: i64,
}

pub fn build_tree(
    entries: &[MessageEntry],
    project: &ProjectStatePaths,
) -> (Vec<TreeNode>, Vec<usize>) {
    let mut nodes: Vec<TreeNode> = Vec::with_capacity(entries.len());
    let mut ordinal_to_idx: HashMap<i64, usize> = HashMap::with_capacity(entries.len());
    let mut call_to_idx: HashMap<String, usize> = HashMap::new();

    for entry in entries {
        let idx = nodes.len();
        ordinal_to_idx.insert(entry.ordinal.0, idx);
        let node = build_entry_node(entry, idx, &mut nodes, &mut call_to_idx, project);
        nodes.push(node);
    }

    let mut roots = Vec::new();
    for idx in 0..nodes.len() {
        if let Some(parent) = nodes.get(idx).and_then(|node| node.parent)
            && let Some(&parent_idx) = ordinal_to_idx.get(&parent.0)
            && parent_idx != idx
            && let Some(parent_node) = nodes.get_mut(parent_idx)
        {
            parent_node.children.push(idx);
        } else {
            roots.push(idx);
        }
    }

    (nodes, roots)
}

fn build_entry_node(
    entry: &MessageEntry,
    idx: usize,
    nodes: &mut [TreeNode],
    call_to_idx: &mut HashMap<String, usize>,
    project: &ProjectStatePaths,
) -> TreeNode {
    match entry.kind {
        EntryKind::UserMessage => {
            let text = serde_json::from_str::<String>(&entry.payload).unwrap_or_default();
            session_notice(&text).map_or_else(
                || build_user_node(entry, &text),
                |notice| build_notice_node(entry, notice),
            )
        }
        EntryKind::AssistantMessage => {
            let text = serde_json::from_str::<String>(&entry.payload).unwrap_or_default();
            TreeNode {
                ordinal: entry.ordinal,
                parent: entry.parent,
                kind: TreeRowKind::Assistant,
                summary: compact_line(&text, 120),
                preview: text.clone(),
                full_text: text,
                timestamp_ms: entry.created_at.0,
                outcome: None,
                rewind: RewindAction::RewindTo(entry.ordinal),
                children: Vec::new(),
            }
        }
        EntryKind::PartialAssistant => build_partial_assistant_node(entry),
        EntryKind::AssistantReasoning => build_reasoning_node(entry),
        EntryKind::ToolCall => build_tool_call_node(entry, idx, call_to_idx),
        EntryKind::ToolResult => build_tool_result_node(entry, nodes, call_to_idx),
        EntryKind::TurnBoundary => TreeNode {
            ordinal: entry.ordinal,
            parent: entry.parent,
            kind: TreeRowKind::TurnBoundary,
            summary: t!(SUMMARY_TURN_BOUNDARY).to_string(),
            preview: String::new(),
            full_text: t!(SUMMARY_TURN_BOUNDARY).to_string(),
            timestamp_ms: entry.created_at.0,
            outcome: None,
            rewind: RewindAction::Unavailable(REWIND_INTERMEDIATE_REASON),
            children: Vec::new(),
        },
        EntryKind::CompactionSummary => build_compaction_node(entry),
        EntryKind::SubtaskReport => build_subtask_report_node(entry, project),
    }
}

fn build_user_node(entry: &MessageEntry, text: &str) -> TreeNode {
    let display = crate::skills::display_text(text).into_owned();
    TreeNode {
        ordinal: entry.ordinal,
        parent: entry.parent,
        kind: TreeRowKind::User,
        summary: compact_line(&display, 120),
        preview: display.clone(),
        full_text: display.clone(),
        timestamp_ms: entry.created_at.0,
        outcome: None,
        rewind: RewindAction::EditUser {
            parent: entry.parent,
            prefill: display,
        },
        children: Vec::new(),
    }
}

fn build_notice_node(entry: &MessageEntry, notice: SessionNotice) -> TreeNode {
    TreeNode {
        ordinal: entry.ordinal,
        parent: entry.parent,
        kind: TreeRowKind::Notice,
        full_text: format!("{}\n{}", notice.title, notice.body),
        summary: notice.title,
        preview: notice.body,
        timestamp_ms: entry.created_at.0,
        outcome: None,
        rewind: RewindAction::RewindTo(entry.ordinal),
        children: Vec::new(),
    }
}

fn build_partial_assistant_node(entry: &MessageEntry) -> TreeNode {
    let text = payload_partial_assistant(&entry.payload).map_or_default(|partial| partial.text);
    TreeNode {
        ordinal: entry.ordinal,
        parent: entry.parent,
        kind: TreeRowKind::Assistant,
        summary: compact_line(&text, 120),
        preview: text.clone(),
        full_text: text,
        timestamp_ms: entry.created_at.0,
        outcome: Some(ToolOutcome::Interrupted),
        rewind: RewindAction::RewindTo(entry.ordinal),
        children: Vec::new(),
    }
}

fn build_reasoning_node(entry: &MessageEntry) -> TreeNode {
    let text =
        serde_json::from_str::<Vec<ReasoningBlock>>(&entry.payload).map_or_default(|blocks| {
            blocks
                .into_iter()
                .filter_map(|block| block.text)
                .collect::<Vec<_>>()
                .join("\n")
        });
    let summary = if text.trim().is_empty() {
        "(reasoning)".to_owned()
    } else {
        compact_line(&text, 120)
    };
    TreeNode {
        ordinal: entry.ordinal,
        parent: entry.parent,
        kind: TreeRowKind::Thinking,
        summary,
        preview: text.clone(),
        full_text: text,
        timestamp_ms: entry.created_at.0,
        outcome: None,
        rewind: RewindAction::Unavailable(REWIND_INTERMEDIATE_REASON),
        children: Vec::new(),
    }
}

fn build_tool_call_node(
    entry: &MessageEntry,
    idx: usize,
    call_to_idx: &mut HashMap<String, usize>,
) -> TreeNode {
    let (call_id, tool_name, arguments) = match serde_json::from_str::<ToolCall>(&entry.payload) {
        Ok(call) => (Some(call.call_id), call.tool_name, call.arguments),
        Err(_) => (None, "tool".to_owned(), entry.payload.clone()),
    };
    if let Some(id) = call_id {
        call_to_idx.insert(id, idx);
    }
    let summary = summarize_tool(&tool_name, &arguments);
    let full_text = if arguments.is_empty() {
        summary.clone()
    } else {
        format!("{summary}\n{arguments}")
    };
    TreeNode {
        ordinal: entry.ordinal,
        parent: entry.parent,
        kind: TreeRowKind::Tool,
        summary,
        preview: arguments,
        full_text,
        timestamp_ms: entry.created_at.0,
        outcome: None,
        rewind: RewindAction::Unavailable(REWIND_INCOMPLETE_TOOL_REASON),
        children: Vec::new(),
    }
}

fn build_tool_result_node(
    entry: &MessageEntry,
    nodes: &mut [TreeNode],
    call_to_idx: &HashMap<String, usize>,
) -> TreeNode {
    let parsed = serde_json::from_str::<ToolResult>(&entry.payload).ok();
    let (outcome, summary, preview, call_id) = match parsed {
        Some(result) => {
            let outcome = Some(result.outcome());
            let summary = summarize_tool(&result.tool_name, &result.operation);
            let preview = result
                .bounded_output
                .clone()
                .unwrap_or_else(|| result.operation.clone());
            (outcome, summary, preview, Some(result.call_id))
        }
        None => (
            Some(ToolOutcome::Unknown),
            t!(SUMMARY_TOOL_RESULT_FALLBACK).to_string(),
            entry.payload.clone(),
            None,
        ),
    };
    if let Some(id) = call_id.as_deref()
        && let Some(&call_idx) = call_to_idx.get(id)
        && let Some(call_node) = nodes.get_mut(call_idx)
    {
        call_node.outcome = outcome;
        call_node.rewind = RewindAction::RewindTo(entry.ordinal);
        if !preview.trim().is_empty() {
            call_node.preview = preview.clone();
            call_node.full_text = format!("{}\n{}", call_node.full_text, preview);
        }
    }
    TreeNode {
        ordinal: entry.ordinal,
        parent: entry.parent,
        kind: TreeRowKind::ToolResult,
        summary,
        preview: preview.clone(),
        full_text: preview,
        timestamp_ms: entry.created_at.0,
        outcome,
        rewind: RewindAction::RewindTo(entry.ordinal),
        children: Vec::new(),
    }
}

fn build_compaction_node(entry: &MessageEntry) -> TreeNode {
    let (summary, text) = match serde_json::from_str::<CompactionSummaryPayload>(&entry.payload) {
        Ok(payload) => {
            let count = (payload.covered_end - payload.covered_start + 1).max(1);
            (
                t!(COMPACTED_ENTRIES, count = count.to_string()).to_string(),
                payload.summary,
            )
        }
        Err(_) => (t!(COMPACTED).to_string(), entry.payload.clone()),
    };
    TreeNode {
        ordinal: entry.ordinal,
        parent: entry.parent,
        kind: TreeRowKind::Compaction,
        summary,
        preview: text.clone(),
        full_text: text,
        timestamp_ms: entry.created_at.0,
        outcome: None,
        rewind: RewindAction::RewindTo(entry.ordinal),
        children: Vec::new(),
    }
}

fn build_subtask_report_node(entry: &MessageEntry, project: &ProjectStatePaths) -> TreeNode {
    let (outcome, summary, preview, full_text) = match payload_subtask_report(&entry.payload) {
        Ok(report) => {
            let outcome = match report.status {
                TaskState::Completed => ToolOutcome::Completed,
                TaskState::Failed => ToolOutcome::Failed,
                TaskState::Interrupted => ToolOutcome::Interrupted,
                TaskState::Queued | TaskState::Running | TaskState::Unknown => ToolOutcome::Unknown,
            };
            let label = compact_line(&report.label, 60);
            let summary = if label.is_empty() {
                report.agent.clone()
            } else {
                format!("{} \"{label}\"", report.agent)
            };
            let preview = report.report.clone();
            let full_text = render_subtask_report(&report.with_output_file_resolved_in(project));
            (Some(outcome), summary, preview, full_text)
        }
        Err(_) => (
            None,
            t!(SUMMARY_SUBTASK_FALLBACK).to_string(),
            entry.payload.clone(),
            entry.payload.clone(),
        ),
    };
    TreeNode {
        ordinal: entry.ordinal,
        parent: entry.parent,
        kind: TreeRowKind::SubtaskReport,
        summary,
        preview,
        full_text,
        timestamp_ms: entry.created_at.0,
        outcome,
        rewind: RewindAction::RewindTo(entry.ordinal),
        children: Vec::new(),
    }
}

fn compact_line(text: &str, max_chars: usize) -> String {
    let single: String = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if single.chars().count() <= max_chars {
        single
    } else {
        let prefix: String = single.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{prefix}…")
    }
}
