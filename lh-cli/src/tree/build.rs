use rust_i18n::t;
use std::collections::{BTreeSet, HashMap};

use lh_core::api::agents::{payload_subtask_report, render_subtask_report};
use lh_core::api::models::{ReasoningBlock, ToolCall};
use lh_core::api::session::{EntryKind, EntryOrdinal, MessageEntry, TaskState, payload_partial_assistant};
use lh_core::api::tools::{ExecutionOutcome, Termination, ToolResult};
use serde::Deserialize;

use super::types::{FlatTreeRow, RewindAction, TreeFilterMode, TreeNode, TreeRowKind};
use crate::transcript::summarize_tool;

use super::strings::{
    INTERRUPTED_SUFFIX, REWIND_INCOMPLETE_TOOL_REASON, REWIND_INTERMEDIATE_REASON,
    SUMMARY_SUBTASK_FALLBACK, SUMMARY_TOOL_RESULT_FALLBACK, SUMMARY_TURN_BOUNDARY, TAG_ASSISTANT,
    TAG_COMPACTION, TAG_RESULT, TAG_SUBTASK, TAG_THINKING, TAG_TOOL, TAG_TURN, TAG_USER,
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
                let suffix = rust_i18n::t!(INTERRUPTED_SUFFIX);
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
                        rust_i18n::t!(SUMMARY_TOOL_RESULT_FALLBACK).to_string(),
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
                summary: rust_i18n::t!(SUMMARY_TURN_BOUNDARY).to_string(),
                preview: String::new(),
                full_text: rust_i18n::t!(SUMMARY_TURN_BOUNDARY).to_string(),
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
                                t!(super::strings::COMPACTED_ENTRIES, count = count.to_string())
                                    .to_string(),
                                payload.summary,
                            )
                        }
                        Err(_) => (
                            t!(super::strings::COMPACTED).to_string(),
                            entry.payload.clone(),
                        ),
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
                        rust_i18n::t!(SUMMARY_SUBTASK_FALLBACK).to_string(),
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

pub fn flatten_visible(
    nodes: &[TreeNode],
    roots: &[usize],
    active_leaf: Option<EntryOrdinal>,
    filter_mode: TreeFilterMode,
    search_query: &str,
    folded: &BTreeSet<EntryOrdinal>,
) -> Vec<FlatTreeRow> {
    if nodes.is_empty() || roots.is_empty() {
        return Vec::new();
    }

    let active_path = collect_active_path(nodes, active_leaf);
    let query_lower = search_query.trim().to_lowercase();

    let mut vis_children = vec![Vec::new(); nodes.len()];
    let mut vis_roots = Vec::new();
    for &root in roots {
        vis_roots.extend(collect_visible_subtree(
            nodes,
            root,
            filter_mode,
            &query_lower,
            &mut vis_children,
        ));
    }

    vis_roots.sort_by_key(|&idx| !active_path.contains(&nodes[idx].ordinal.0));
    for children in &mut vis_children {
        children.sort_by_key(|&idx| !active_path.contains(&nodes[idx].ordinal.0));
    }

    let mut out = Vec::new();
    emit_siblings(
        nodes,
        &vis_children,
        &vis_roots,
        0,
        &[],
        active_leaf,
        &active_path,
        folded,
        &mut out,
    );
    out
}

#[allow(clippy::too_many_arguments)]
fn emit_siblings(
    nodes: &[TreeNode],
    vis_children: &[Vec<usize>],
    siblings: &[usize],
    indent: usize,
    gutters: &[(usize, bool)],
    active_leaf: Option<EntryOrdinal>,
    active_path: &BTreeSet<i64>,
    folded: &BTreeSet<EntryOrdinal>,
    out: &mut Vec<FlatTreeRow>,
) {
    let show_connector = siblings.len() > 1;
    let total = siblings.len();

    for (pos, &node_index) in siblings.iter().enumerate() {
        let is_last = pos + 1 == total;
        let node = &nodes[node_index];
        let children = &vis_children[node_index];
        let foldable = !children.is_empty();
        let is_folded = foldable && folded.contains(&node.ordinal);
        let on_active_path = active_path.contains(&node.ordinal.0);
        let is_active_leaf = Some(node.ordinal) == active_leaf
            || matches!(node.rewind, RewindAction::RewindTo(ordinal) if Some(ordinal) == active_leaf);

        out.push(FlatTreeRow {
            node_index,
            indent,
            show_connector,
            is_last,
            gutters: gutters.to_vec(),
            on_active_path,
            is_active_leaf,
            foldable,
            folded: is_folded,
        });

        if !is_folded && !children.is_empty() {
            let (next_indent, next_gutters) = if show_connector {
                let mut next = gutters.to_vec();
                next.push((indent, !is_last));
                (indent + 1, next)
            } else {
                (indent, gutters.to_vec())
            };
            emit_siblings(
                nodes,
                vis_children,
                children,
                next_indent,
                &next_gutters,
                active_leaf,
                active_path,
                folded,
                out,
            );
        }
    }
}

fn collect_visible_subtree(
    nodes: &[TreeNode],
    idx: usize,
    filter_mode: TreeFilterMode,
    query_lower: &str,
    vis_children: &mut [Vec<usize>],
) -> Vec<usize> {
    let mut promoted = Vec::new();
    for &child in &nodes[idx].children {
        promoted.extend(collect_visible_subtree(
            nodes,
            child,
            filter_mode,
            query_lower,
            vis_children,
        ));
    }

    if is_node_visible(&nodes[idx], filter_mode, query_lower) {
        vis_children[idx] = promoted;
        vec![idx]
    } else {
        promoted
    }
}

fn collect_active_path(nodes: &[TreeNode], active_leaf: Option<EntryOrdinal>) -> BTreeSet<i64> {
    let mut path = BTreeSet::new();
    let Some(mut current) = active_leaf else {
        return path;
    };
    let ordinal_to_idx: HashMap<i64, usize> = nodes
        .iter()
        .enumerate()
        .map(|(idx, node)| (node.ordinal.0, idx))
        .collect();
    while path.insert(current.0) {
        let Some(&idx) = ordinal_to_idx.get(&current.0) else {
            break;
        };
        let Some(parent) = nodes[idx].parent else {
            break;
        };
        current = parent;
    }
    path
}

fn is_node_visible(node: &TreeNode, filter_mode: TreeFilterMode, query_lower: &str) -> bool {
    let kind_match = match filter_mode {
        TreeFilterMode::Default => matches!(
            node.kind,
            TreeRowKind::User
                | TreeRowKind::Assistant
                | TreeRowKind::Tool
                | TreeRowKind::SubtaskReport
                | TreeRowKind::Compaction
        ),
        TreeFilterMode::Messages => matches!(
            node.kind,
            TreeRowKind::User | TreeRowKind::Assistant | TreeRowKind::Compaction
        ),
        TreeFilterMode::User => matches!(node.kind, TreeRowKind::User),
        TreeFilterMode::All => true,
    };
    if !kind_match {
        return false;
    }
    if query_lower.is_empty() {
        return true;
    }
    node.summary.to_lowercase().contains(query_lower)
        || node.full_text.to_lowercase().contains(query_lower)
        || kind_search_tag(node.kind).contains(query_lower)
}

fn kind_search_tag(kind: TreeRowKind) -> String {
    match kind {
        TreeRowKind::User => rust_i18n::t!(TAG_USER).to_string(),
        TreeRowKind::Assistant => rust_i18n::t!(TAG_ASSISTANT).to_string(),
        TreeRowKind::Tool => rust_i18n::t!(TAG_TOOL).to_string(),
        TreeRowKind::Thinking => rust_i18n::t!(TAG_THINKING).to_string(),
        TreeRowKind::ToolResult => rust_i18n::t!(TAG_RESULT).to_string(),
        TreeRowKind::SubtaskReport => rust_i18n::t!(TAG_SUBTASK).to_string(),
        TreeRowKind::Compaction => rust_i18n::t!(TAG_COMPACTION).to_string(),
        TreeRowKind::TurnBoundary => rust_i18n::t!(TAG_TURN).to_string(),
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
