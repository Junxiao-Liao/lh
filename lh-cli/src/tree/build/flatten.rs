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

    let VisibleTree {
        roots: mut vis_roots,
        children: mut vis_children,
    } = visible_tree(nodes, roots, |node| {
        is_node_visible(node, filter_mode, &query_lower)
    });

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

    rows_in_order(&vis_roots, |node_index| {
        let node = nodes.get(node_index)?;
        let children = vis_children.get(node_index)?.as_slice();
        let on_active_path = active_path.contains(&node.ordinal.0);
        let is_folded = !children.is_empty() && folded.contains(&node.ordinal);
        let continues_below = !is_folded
            && children.iter().any(|&child| {
                nodes
                    .get(child)
                    .is_some_and(|child| active_path.contains(&child.ordinal.0))
            });
        Some(RowState {
            children,
            is_folded,
            on_active_path,
            is_active_leaf: on_active_path && !continues_below,
        })
    })
}

struct VisibleTree {
    roots: Vec<usize>,
    children: Vec<Vec<usize>>,
}

struct RowState<'a> {
    children: &'a [usize],
    is_folded: bool,
    on_active_path: bool,
    is_active_leaf: bool,
}

struct WaitingRow {
    node_index: usize,
    indent: usize,
    show_connector: bool,
    is_last: bool,
    gutters: Vec<(usize, bool)>,
}

fn siblings_from_last(
    siblings: &[usize],
    indent: usize,
    gutters: &[(usize, bool)],
) -> impl Iterator<Item = WaitingRow> {
    let show_connector = siblings.len() > 1;
    siblings
        .iter()
        .rev()
        .enumerate()
        .map(move |(from_last, &node_index)| WaitingRow {
            node_index,
            indent,
            show_connector,
            is_last: from_last == 0,
            gutters: gutters.to_vec(),
        })
}

fn rows_in_order<'a>(
    roots: &[usize],
    state_of: impl Fn(usize) -> Option<RowState<'a>>,
) -> Vec<FlatTreeRow> {
    let mut rows = Vec::new();
    let mut waiting: Vec<WaitingRow> = siblings_from_last(roots, 0, &[]).collect();
    while let Some(row) = waiting.pop() {
        let Some(state) = state_of(row.node_index) else {
            continue;
        };
        if !state.is_folded {
            let own_gutter = row.show_connector.then_some((row.indent, !row.is_last));
            let gutters: Vec<_> = row.gutters.iter().copied().chain(own_gutter).collect();
            let indent = row.indent + usize::from(row.show_connector);
            waiting.extend(siblings_from_last(state.children, indent, &gutters));
        }
        rows.push(FlatTreeRow {
            node_index: row.node_index,
            indent: row.indent,
            show_connector: row.show_connector,
            is_last: row.is_last,
            gutters: row.gutters,
            on_active_path: state.on_active_path,
            is_active_leaf: state.is_active_leaf,
            foldable: !state.children.is_empty(),
            folded: state.is_folded,
        });
    }
    rows
}

fn visible_tree(
    nodes: &[TreeNode],
    roots: &[usize],
    is_visible: impl Fn(&TreeNode) -> bool,
) -> VisibleTree {
    let mut shown_for = vec![Vec::new(); nodes.len()];
    let mut children = vec![Vec::new(); nodes.len()];
    for index in parents_first(nodes, roots).into_iter().rev() {
        let Some(node) = nodes.get(index) else {
            continue;
        };
        let below = take_shown(&mut shown_for, &node.children);
        let shown = if is_visible(node) {
            if let Some(slot) = children.get_mut(index) {
                *slot = below;
            }
            vec![index]
        } else {
            below
        };
        if let Some(slot) = shown_for.get_mut(index) {
            *slot = shown;
        }
    }
    VisibleTree {
        roots: take_shown(&mut shown_for, roots),
        children,
    }
}

fn take_shown(shown_for: &mut [Vec<usize>], indexes: &[usize]) -> Vec<usize> {
    indexes
        .iter()
        .filter_map(|&index| shown_for.get_mut(index).map(std::mem::take))
        .flatten()
        .collect()
}

fn parents_first(nodes: &[TreeNode], roots: &[usize]) -> Vec<usize> {
    let mut order = Vec::new();
    let mut waiting = roots.to_vec();
    while let Some(index) = waiting.pop() {
        order.push(index);
        if let Some(node) = nodes.get(index) {
            waiting.extend(&node.children);
        }
    }
    order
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
