use crate::{
    composer::{Editor, apply_editing_key},
    keymap::Action,
    selection::Selection,
    terminal::Key,
};

const PAGE_ROWS: usize = 8;

pub struct SearchList {
    pub selection: Selection,
    pub search: Editor,
    pub scroll_offset: Option<usize>,
}

impl SearchList {
    pub fn new(labels: Vec<String>) -> Self {
        Self {
            selection: Selection::new(labels),
            search: Editor::new(),
            scroll_offset: None,
        }
    }

    pub fn search_for(&mut self, text: &str) {
        self.search.set_text(text);
        self.apply_search();
    }

    pub fn replace_labels(&mut self, labels: Vec<String>, selected: Option<usize>) {
        self.selection = Selection::new(labels);
        self.selection.set_filter(&self.search.text());
        let position = self
            .selection
            .visible()
            .iter()
            .position(|(index, _)| Some(*index) == selected);
        self.selection.select_position(position.unwrap_or_default());
    }

    pub fn paste(&mut self, text: &str) {
        self.search.insert(text);
        self.apply_search();
    }

    pub fn handle_key(&mut self, key: Key, action: Option<Action>) {
        match key {
            Key::Up => self.selection.move_up(),
            Key::Down => self.selection.move_down(),
            Key::PageUp => self.selection.move_page_up(PAGE_ROWS),
            Key::PageDown => self.selection.move_page_down(PAGE_ROWS),
            _ => {
                if !edit_text(&mut self.search, key, action) {
                    return;
                }
                self.apply_search();
            }
        }
        self.scroll_offset = None;
    }

    pub fn click(&mut self, position: usize) -> bool {
        let was_selected = self.selection.selected_position() == position;
        self.selection.select_position(position);
        was_selected
    }

    fn apply_search(&mut self) {
        let text = self.search.text();
        if self.selection.filter() != text {
            self.selection.set_filter(&text);
            self.scroll_offset = None;
        }
    }
}

pub(crate) fn edit_text(editor: &mut Editor, key: Key, action: Option<Action>) -> bool {
    if apply_editing_key(editor, key, action) {
        return true;
    }
    match key {
        Key::Backspace => editor.backspace(),
        Key::Char(character) => editor.insert_char(character),
        _ => return false,
    }
    true
}
