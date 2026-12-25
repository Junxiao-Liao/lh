use std::collections::{BTreeSet, HashMap};

use lh_core::api::session::EntryOrdinal;
use rust_i18n::t;

use crate::tree::{
    strings::{
        TAG_ASSISTANT, TAG_COMPACTION, TAG_RESULT, TAG_SUBTASK, TAG_THINKING, TAG_TOOL, TAG_TURN,
        TAG_USER,
    },
    types::{FlatTreeRow, TreeFilterMode, TreeNode, TreeRowKind},
};

struct EmitContext<'a> {
    nodes: &'a [TreeNode],
    vis_children: &'a [Vec<usize>],
    active_path: &'a BTreeSet<i64>,
    folded: &'a BTreeSet<EntryOrdinal>,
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

    vis_roots.sort_by_key(|&idx| {
        nodes
            .get(idx)
            .is_none_or(|node| !active_path.contains(&node.ordinal.0))
    });
    for children in &mut vis_children {
        children.sort_by_key(|&idx| {
            nodes
                .get(idx)
                .is_none_or(|node| !active_path.contains(&node.ordinal.0))
        });
    }

    let ctx = EmitContext {
        nodes,
        vis_children: &vis_children,
        active_path: &active_path,
        folded,
    };
    let mut out = Vec::new();
    emit_siblings(&ctx, &vis_roots, 0, &[], &mut out);
    out
}

fn emit_siblings(
    ctx: &EmitContext<'_>,
    siblings: &[usize],
    indent: usize,
    gutters: &[(usize, bool)],
    out: &mut Vec<FlatTreeRow>,
) {
    let show_connector = siblings.len() > 1;
    let total = siblings.len();

    for (pos, &node_index) in siblings.iter().enumerate() {
        let is_last = pos + 1 == total;
        let Some(node) = ctx.nodes.get(node_index) else {
            continue;
        };
        let children = ctx
            .vis_children
            .get(node_index)
            .map_or(&[][..], Vec::as_slice);
        let foldable = !children.is_empty();
        let is_folded = foldable && ctx.folded.contains(&node.ordinal);
        let on_active_path = ctx.active_path.contains(&node.ordinal.0);
        let continues_below = !is_folded
            && children.iter().any(|&child| {
                ctx.nodes
                    .get(child)
                    .is_some_and(|child| ctx.active_path.contains(&child.ordinal.0))
            });
        let is_active_leaf = on_active_path && !continues_below;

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
            emit_siblings(ctx, children, next_indent, &next_gutters, out);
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
    let Some(node) = nodes.get(idx) else {
        return Vec::new();
    };
    let mut promoted = Vec::new();
    for &child in &node.children {
        promoted.extend(collect_visible_subtree(
            nodes,
            child,
            filter_mode,
            query_lower,
            vis_children,
        ));
    }

    if is_node_visible(node, filter_mode, query_lower) {
        if let Some(slot) = vis_children.get_mut(idx) {
            *slot = promoted;
        }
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
        let Some(parent) = nodes.get(idx).and_then(|node| node.parent) else {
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
                | TreeRowKind::Notice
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
        TreeRowKind::User => t!(TAG_USER).to_string(),
        TreeRowKind::Assistant => t!(TAG_ASSISTANT).to_string(),
        TreeRowKind::Tool => t!(TAG_TOOL).to_string(),
        TreeRowKind::Thinking => t!(TAG_THINKING).to_string(),
        TreeRowKind::ToolResult => t!(TAG_RESULT).to_string(),
        TreeRowKind::SubtaskReport | TreeRowKind::Notice => t!(TAG_SUBTASK).to_string(),
        TreeRowKind::Compaction => t!(TAG_COMPACTION).to_string(),
        TreeRowKind::TurnBoundary => t!(TAG_TURN).to_string(),
    }
}
