use crate::selection::Selection;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKind {
    Commands,
    Files,
}

#[derive(Clone, Debug)]
pub struct Menu {
    pub kind: MenuKind,
    pub selection: Selection,
}

impl Menu {
    pub fn commands(names: Vec<String>) -> Self {
        Self {
            kind: MenuKind::Commands,
            selection: Selection::new(names),
        }
    }

    pub fn files(paths: Vec<String>) -> Self {
        Self {
            kind: MenuKind::Files,
            selection: Selection::new(paths),
        }
    }

    pub fn set_filter(&mut self, filter: &str) {
        self.selection.set_filter(filter);
    }
}