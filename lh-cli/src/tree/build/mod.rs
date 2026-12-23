mod flatten;

use std::collections::HashMap;

use lh_core::api::agents::{payload_subtask_report, render_subtask_report};
use lh_core::api::models::{ReasoningBlock, ToolCall};
use lh_core::api::session::{EntryKind, MessageEntry, TaskState, payload_partial_assistant};
use lh_core::api::tools::{ExecutionOutcome, Termination, ToolResult};
use rust_i18n::t;
use serde::Deserialize;

pub use self::flatten::flatten_visible;
use crate::{
    transcript::summarize_tool,
    tree::{
        strings::{
            COMPACTED, COMPACTED_ENTRIES, INTERRUPTED_SUFFIX, REWIND_INCOMPLETE_TOOL_REASON,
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

pub fn build_tree(entries: &[MessageEntry]) -> (Vec<TreeNode>, Vec<usize>) {
    let mut nodes: Vec<TreeNode> = Vec::with_capacity(entries.len());
    let mut ordinal_to_idx: HashMap<i64, usize> = HashMap::with_capacity(entries.len());
    let mut call_to_idx: HashMap<String, usize> = HashMap::new();

    for entry in entries {
        let idx = nodes.len();
        ordinal_to_idx.insert(entry.ordinal.0, idx);

        let node = match entry.kind {
            EntryKind::UserMessage => {
                let text = serde_json::from_str::<String>(&entry.payload).unwrap_or_default();
                let display = crate::skills::display_text(&text).into_owned();
                TreeNode {
                    ordinal: entry.ordinal,
                    parent: entry.parent,
                    kind: TreeRowKind::User,
                    summary: compact_line(&display, 120),
                    preview: display.clone(),
                    full_text: display.clone(),
                    timestamp_ms: entry.created_at.0,
                    tool_ok: None,
                    rewind: RewindAction::EditUser {
                        parent: entry.parent,
                        prefill: display,
                    },
                    children: Vec::new(),
                }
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
                    tool_ok: None,
                    rewind: RewindAction::RewindTo(entry.ordinal),
                    children: Vec::new(),
                }
            }
            EntryKind::PartialAssistant => {
                let suffix = t!(INTERRUPTED_SUFFIX);
                let text = payload_partial_assistant(&entry.payload)
                    .map(|partial| {
                        if partial.text.trim().is_empty() {
                            suffix.to_string()
                        } else {
                            format!("{}\n{suffix}", partial.text)
                        }
                    })
                    .unwrap_or_else(|_| suffix.to_string());
                TreeNode {
                    ordinal: entry.ordinal,
                    parent: entry.parent,
                    kind: TreeRowKind::Assistant,
                    summary: compact_line(&text, 120),
                    preview: text.clone(),
                    full_text: text,
                    timestamp_ms: entry.created_at.0,
                    tool_ok: Some(false),
                    rewind: RewindAction::RewindTo(entry.ordinal),
                    children: Vec::new(),
                }
            }
            EntryKind::AssistantReasoning => {
                let text = serde_json::from_str::<Vec<ReasoningBlock>>(&entry.payload)
                    .map(|blocks| {
                        blocks
                            .into_iter()
                            .filter_map(|block| block.text)
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_default();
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
                    tool_ok: None,
                    rewind: RewindAction::Unavailable(REWIND_INTERMEDIATE_REASON),
                    children: Vec::new(),
                }
            }
            EntryKind::ToolCall => {
                let (call_id, tool_name, arguments) =
                    match serde_json::from_str::<ToolCall>(&entry.payload) {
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
                    tool_ok: None,
                    rewind: RewindAction::Unavailable(REWIND_INCOMPLETE_TOOL_REASON),
                    children: Vec::new(),
                }
            }
            EntryKind::ToolResult => {
                let parsed = serde_json::from_str::<ToolResult>(&entry.payload).ok();
                let (ok, summary, preview, call_id) = match parsed {
                    Some(result) => {
                        let ok = result.execution_outcome == ExecutionOutcome::Completed
                            && !matches!(result.termination, Some(Termination::Interrupted));
                        let summary = summarize_tool(&result.tool_name, &result.operation);
                        let preview = result
                            .bounded_output
                            .clone()
                            .unwrap_or_else(|| result.operation.clone());
                        (ok, summary, preview, Some(result.call_id))
                    }
                    None => (
                        false,
                        t!(SUMMARY_TOOL_RESULT_FALLBACK).to_string(),
                        entry.payload.clone(),
                        None,
                    ),
                };
                if let Some(id) = call_id.as_deref()
                    && let Some(&call_idx) = call_to_idx.get(id)
                {
                    nodes[call_idx].tool_ok = Some(ok);
                    nodes[call_idx].rewind = RewindAction::RewindTo(entry.ordinal);
                    if !preview.trim().is_empty() {
                        nodes[call_idx].preview = preview.clone();
                        nodes[call_idx].full_text =
                            format!("{}\n{}", nodes[call_idx].full_text, preview);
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
                    tool_ok: Some(ok),
                    rewind: RewindAction::RewindTo(entry.ordinal),
                    children: Vec::new(),
                }
            }
            EntryKind::TurnBoundary => TreeNode {
                ordinal: entry.ordinal,
                parent: entry.parent,
                kind: TreeRowKind::TurnBoundary,
                summary: t!(SUMMARY_TURN_BOUNDARY).to_string(),
                preview: String::new(),
                full_text: t!(SUMMARY_TURN_BOUNDARY).to_string(),
                timestamp_ms: entry.created_at.0,
                tool_ok: None,
                rewind: RewindAction::Unavailable(REWIND_INTERMEDIATE_REASON),
                children: Vec::new(),
            },
            EntryKind::CompactionSummary => {
                let (summary, text) =
                    match serde_json::from_str::<CompactionSummaryPayload>(&entry.payload) {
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
                    tool_ok: None,
                    rewind: RewindAction::RewindTo(entry.ordinal),
                    children: Vec::new(),
                }
            }
            EntryKind::SubtaskReport => {
                let (ok, summary, preview, full_text) = match payload_subtask_report(&entry.payload)
                {
                    Ok(report) => {
                        let ok = match report.status {
                            TaskState::Completed => Some(true),
                            TaskState::Failed | TaskState::Interrupted => Some(false),
                            TaskState::Queued | TaskState::Running | TaskState::Unknown => None,
                        };
                        let label = compact_line(&report.label, 60);
                        let summary = if label.is_empty() {
                            report.agent.clone()
                        } else {
                            format!("{} \"{label}\"", report.agent)
                        };
                        let preview = report.report.clone();
                        let full_text = render_subtask_report(&report);
                        (ok, summary, preview, full_text)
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
                    tool_ok: ok,
                    rewind: RewindAction::RewindTo(entry.ordinal),
                    children: Vec::new(),
                }
            }
        };
        nodes.push(node);
    }

    let mut roots = Vec::new();
    for idx in 0..nodes.len() {
        if let Some(parent) = nodes[idx].parent
            && let Some(&parent_idx) = ordinal_to_idx.get(&parent.0)
            && parent_idx != idx
        {
            nodes[parent_idx].children.push(idx);
        } else {
            roots.push(idx);
        }
    }

    (nodes, roots)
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
