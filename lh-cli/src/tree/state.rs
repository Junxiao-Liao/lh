use std::collections::{BTreeSet, HashMap};

use lh_core::{EntryOrdinal, MessageEntry};

use super::{
    build::{build_tree, flatten_visible},
    types::{FlatTreeRow, TreeFilterMode, TreeNode},
};
use crate::composer::Editor;

pub struct TreeState {
    pub nodes: Vec<TreeNode>,
    pub roots: Vec<usize>,
    pub active_leaf: Option<EntryOrdinal>,
    pub filter: TreeFilterMode,
    pub search_active: bool,
    pub search_editor: Editor,
    pub folded: BTreeSet<EntryOrdinal>,
    pub rows: Vec<FlatTreeRow>,
    pub selected: usize,
    pub scroll_offset: Option<usize>,
    pub show_keys: bool,
    pub keys_scroll_offset: Option<usize>,
}

impl TreeState {
    pub fn new(entries: &[MessageEntry], active_leaf: Option<EntryOrdinal>) -> Self {
        let (nodes, roots) = build_tree(entries);
        let folded = BTreeSet::new();
        let rows = flatten_visible(
            &nodes,
            &roots,
            active_leaf,
            TreeFilterMode::Default,
            "",
            &folded,
        );
        let selected = initial_selection(&rows);
        Self {
            nodes,
            roots,
            active_leaf,
            filter: TreeFilterMode::Default,
            search_active: false,
            search_editor: Editor::new(),
            folded,
            rows,
            selected,
            scroll_offset: None,
            show_keys: false,
            keys_scroll_offset: None,
        }
    }

    pub fn selected_row(&self) -> Option<&FlatTreeRow> {
        self.rows.get(self.selected)
    }

    pub fn selected_node(&self) -> Option<&TreeNode> {
        self.selected_row()
            .and_then(|row| self.nodes.get(row.node_index))
    }

    pub fn move_up(&mut self) {
        if !self.rows.is_empty() {
            self.selected = self.selected.saturating_sub(1);
        }
        self.scroll_offset = None;
    }

    pub fn move_down(&mut self) {
        if !self.rows.is_empty() {
            self.selected = (self.selected + 1).min(self.rows.len() - 1);
        }
        self.scroll_offset = None;
    }

    pub fn page_up(&mut self, page_size: usize) {
        if !self.rows.is_empty() {
            self.selected = self.selected.saturating_sub(page_size.max(1));
        }
        self.scroll_offset = None;
    }

    pub fn page_down(&mut self, page_size: usize) {
        if !self.rows.is_empty() {
            self.selected = (self.selected + page_size.max(1)).min(self.rows.len() - 1);
        }
        self.scroll_offset = None;
    }

    pub fn cycle_filter_next(&mut self) {
        self.filter = self.filter.next();
        self.sync_search();
    }

    pub fn cycle_filter_prev(&mut self) {
        self.filter = self.filter.prev();
        self.sync_search();
    }

    pub fn fold_or_parent(&mut self) {
        self.scroll_offset = None;
        let Some(row) = self.rows.get(self.selected) else {
            return;
        };
        let node = &self.nodes[row.node_index];
        let ordinal = node.ordinal;
        if row.foldable && !row.folded {
            self.folded.insert(ordinal);
            self.rebuild_rows();
            return;
        }
        if let Some(parent_pos) = self.find_visible_ancestor_row(node.parent) {
            self.selected = parent_pos;
        }
    }

    pub fn unfold_or_child(&mut self) {
        self.scroll_offset = None;
        let Some(row) = self.rows.get(self.selected) else {
            return;
        };
        let ordinal = self.nodes[row.node_index].ordinal;
        if row.folded {
            self.folded.remove(&ordinal);
            self.rebuild_rows();
            return;
        }
        if row.foldable && self.selected + 1 < self.rows.len() {
            self.selected += 1;
        }
    }

    pub fn jump_prev_branch(&mut self) {
        self.scroll_offset = None;
        if self.selected == 0 || self.rows.is_empty() {
            return;
        }
        if let Some(pos) = (0..self.selected)
            .rev()
            .find(|&idx| self.rows[idx].show_connector)
        {
            self.selected = pos;
        }
    }

    pub fn jump_next_branch(&mut self) {
        self.scroll_offset = None;
        if self.rows.is_empty() || self.selected + 1 >= self.rows.len() {
            return;
        }
        if let Some(pos) = ((self.selected + 1)..self.rows.len())
            .find(|&idx| self.rows[idx].show_connector)
        {
            self.selected = pos;
        }
    }

    pub fn start_search(&mut self) {
        self.search_active = true;
    }

    pub fn confirm_search(&mut self) {
        self.search_active = false;
    }

    pub fn clear_search(&mut self) {
        self.search_active = false;
        self.search_editor.clear();
        self.sync_search();
    }

    pub fn sync_search(&mut self) {
        self.scroll_offset = None;
        self.rebuild_rows();
    }

    pub fn set_filter(&mut self, filter: TreeFilterMode) {
        self.filter = filter;
        self.sync_search();
    }

    pub fn set_scroll(&mut self, offset: usize) {
        if self.show_keys {
            self.keys_scroll_offset = Some(offset);
        } else {
            self.scroll_offset = Some(offset);
        }
    }

    pub fn scroll_keys_up(&mut self, amount: usize) {
        let current = self.keys_scroll_offset.unwrap_or(0);
        self.keys_scroll_offset = Some(current.saturating_sub(amount));
    }

    pub fn scroll_keys_down(&mut self, amount: usize) {
        let current = self.keys_scroll_offset.unwrap_or(0);
        self.keys_scroll_offset = Some(current.saturating_add(amount));
    }

    fn rebuild_rows(&mut self) {
        let anchor = self.selected_node().map(|node| node.ordinal);
        let query = self.search_editor.text();
        self.rows = flatten_visible(
            &self.nodes,
            &self.roots,
            self.active_leaf,
            self.filter,
            &query,
            &self.folded,
        );
        if self.rows.is_empty() {
            self.selected = 0;
            return;
        }
        if let Some(ord) = anchor {
            if let Some(pos) = self
                .rows
                .iter()
                .position(|row| self.nodes[row.node_index].ordinal == ord)
            {
                self.selected = pos;
                return;
            }
            if let Some(pos) = self.find_visible_ancestor_row(Some(ord)) {
                self.selected = pos;
                return;
            }
        }
        self.selected = initial_selection(&self.rows);
    }

    fn find_visible_ancestor_row(&self, start: Option<EntryOrdinal>) -> Option<usize> {
        let ordinal_to_idx: HashMap<i64, usize> = self
            .nodes
            .iter()
            .enumerate()
            .map(|(idx, node)| (node.ordinal.0, idx))
            .collect();
        let mut seen = BTreeSet::new();
        let mut current = start;
        while let Some(ord) = current {
            if !seen.insert(ord.0) {
                break;
            }
            if let Some(pos) = self
                .rows
                .iter()
                .position(|row| self.nodes[row.node_index].ordinal == ord)
            {
                return Some(pos);
            }
            current = ordinal_to_idx
                .get(&ord.0)
                .and_then(|&idx| self.nodes[idx].parent);
        }
        None
    }
}

fn initial_selection(rows: &[FlatTreeRow]) -> usize {
    if let Some(pos) = rows.iter().position(|row| row.is_active_leaf) {
        return pos;
    }
    if let Some(pos) = rows.iter().rposition(|row| row.on_active_path) {
        return pos;
    }
    rows.len().saturating_sub(1)
}
