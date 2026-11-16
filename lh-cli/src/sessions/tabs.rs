//! The tab strip: one session has at most one tab, opening an existing session
//! focuses its tab, and the strip appears only with more than one view.

#[derive(Clone, Debug)]
pub struct TabEntry {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, Default)]
pub struct Tabs {
    entries: Vec<TabEntry>,
    active: usize,
}

impl Tabs {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn entries(&self) -> &[TabEntry] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn active_index(&self) -> usize {
        self.active
    }

    pub fn active_id(&self) -> Option<&str> {
        self.entries.get(self.active).map(|entry| entry.id.as_str())
    }

    /// Opens a session tab, focusing an existing one. Returns its index.
    pub fn open(&mut self, id: &str, title: &str) -> usize {
        if let Some(index) = self.entries.iter().position(|entry| entry.id == id) {
            self.active = index;
            return index;
        }
        self.entries.push(TabEntry {
            id: id.to_owned(),
            title: title.to_owned(),
        });
        self.active = self.entries.len() - 1;
        self.active
    }

    pub fn close(&mut self, index: usize) {
        if index < self.entries.len() {
            self.entries.remove(index);
            if self.active >= self.entries.len() {
                self.active = self.entries.len().saturating_sub(1);
            }
        }
    }

    pub fn next(&mut self) {
        if !self.entries.is_empty() {
            self.active = (self.active + 1) % self.entries.len();
        }
    }

    pub fn previous(&mut self) {
        if !self.entries.is_empty() {
            self.active = self.active.checked_sub(1).unwrap_or(self.entries.len() - 1);
        }
    }

    pub fn set_title(&mut self, id: &str, title: &str) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) {
            entry.title = title.to_owned();
        }
    }
}