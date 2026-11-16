//! A filtered selection list: arrows move, typing narrows, Enter confirms the
//! highlighted item. The filter never names an option directly — it only
//! narrows the list, per the terminal interaction principle.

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
        let needle = filter.to_ascii_lowercase();
        self.filtered = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| needle.is_empty() || item.to_ascii_lowercase().contains(&needle))
            .map(|(index, _)| index)
            .collect();
        self.selected = 0;
    }

    pub fn move_up(&mut self) {
        if self.filtered.is_empty() {
            return;
        }
        self.selected = self.selected.checked_sub(1).unwrap_or(self.filtered.len() - 1);
    }

    pub fn move_down(&mut self) {
        if self.filtered.is_empty() {
            return;
        }
        self.selected = (self.selected + 1) % self.filtered.len();
    }

    pub fn filter(&self) -> &str {
        &self.filter
    }

    pub fn len(&self) -> usize {
        self.filtered.len()
    }

    pub fn is_empty(&self) -> bool {
        self.filtered.is_empty()
    }

    /// The visible items with their original indices, in filter order.
    pub fn visible(&self) -> Vec<(usize, &str)> {
        self.filtered
            .iter()
            .map(|index| (*index, self.items[*index].as_str()))
            .collect()
    }

    pub fn selected_position(&self) -> usize {
        self.selected
    }

    /// The original index of the highlighted item, if any.
    pub fn selected_index(&self) -> Option<usize> {
        self.filtered.get(self.selected).copied()
    }

    pub fn selected_item(&self) -> Option<&str> {
        self.selected_index().map(|index| self.items[index].as_str())
    }
}