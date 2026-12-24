use crate::fuzzy::filter_ranked;

#[derive(Clone, Debug)]
pub struct Selection {
    items: Vec<String>,
    filtered: Vec<usize>,
    filter: String,
    selected: usize,
}

impl Selection {
    pub fn new(items: Vec<String>) -> Self {
        let filtered = (0..items.len()).collect();
        Self {
            items,
            filtered,
            filter: String::new(),
            selected: 0,
        }
    }

    pub fn set_filter(&mut self, filter: &str) {
        self.filter = filter.to_owned();
        self.filtered = filter_ranked(&self.items, filter);
        self.selected = 0;
    }

    pub fn move_up(&mut self) {
        if self.filtered.is_empty() {
            return;
        }
        self.selected = self
            .selected
            .checked_sub(1)
            .unwrap_or(self.filtered.len() - 1);
    }

    pub fn move_down(&mut self) {
        if self.filtered.is_empty() {
            return;
        }
        self.selected = (self.selected + 1) % self.filtered.len();
    }

    pub fn move_page_up(&mut self, page: usize) {
        if self.filtered.is_empty() {
            return;
        }
        self.selected = self.selected.saturating_sub(page.max(1));
    }

    pub fn move_page_down(&mut self, page: usize) {
        if self.filtered.is_empty() {
            return;
        }
        let last = self.filtered.len() - 1;
        self.selected = (self.selected + page.max(1)).min(last);
    }

    pub fn select_position(&mut self, position: usize) {
        if self.filtered.is_empty() {
            self.selected = 0;
        } else {
            self.selected = position.min(self.filtered.len() - 1);
        }
    }

    pub fn filter(&self) -> &str {
        &self.filter
    }

    pub fn len(&self) -> usize {
        self.filtered.len()
    }

    pub fn total_len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.filtered.is_empty()
    }

    pub fn visible(&self) -> Vec<(usize, &str)> {
        self.filtered
            .iter()
            .filter_map(|&index| self.items.get(index).map(|item| (index, item.as_str())))
            .collect()
    }

    pub fn window(&self, max_rows: usize) -> (usize, Vec<(usize, &str)>) {
        if max_rows == 0 || self.filtered.is_empty() {
            return (0, Vec::new());
        }
        let len = self.filtered.len();
        let count = len.min(max_rows);
        let start = if len <= count {
            0
        } else {
            let half = count / 2;
            self.selected.saturating_sub(half).min(len - count)
        };
        self.window_at(max_rows, start)
    }

    pub fn window_at(&self, max_rows: usize, offset: usize) -> (usize, Vec<(usize, &str)>) {
        if max_rows == 0 || self.filtered.is_empty() {
            return (0, Vec::new());
        }
        let len = self.filtered.len();
        let count = len.min(max_rows);
        let start = offset.min(len.saturating_sub(count));
        let slice = self
            .filtered
            .get(start..start + count)
            .unwrap_or(&[])
            .iter()
            .filter_map(|&index| self.items.get(index).map(|item| (index, item.as_str())))
            .collect();
        (start, slice)
    }

    pub fn selected_position(&self) -> usize {
        self.selected
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.filtered.get(self.selected).copied()
    }

    pub fn selected_item(&self) -> Option<&str> {
        self.selected_index()
            .and_then(|index| self.items.get(index).map(String::as_str))
    }
}
