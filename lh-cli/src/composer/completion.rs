use super::editor::Editor;
use crate::selection::Selection;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKind {
    Commands,
    Files,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineTrigger {
    pub kind: MenuKind,
    pub line_index: usize,
    pub start_char: usize,
    pub end_char: usize,
    pub query: String,
}

#[derive(Clone, Debug)]
pub struct Menu {
    pub kind: MenuKind,
    pub line_index: usize,
    pub start_char: usize,
    pub end_char: usize,
    pub query: String,
    pub selection: Selection,
    pub scroll_offset: Option<usize>,
    pub pending_file_request: Option<u64>,
}

impl Menu {
    pub fn commands(names: Vec<String>, trigger: &InlineTrigger) -> Self {
        let mut selection = Selection::new(names);
        selection.set_filter(&trigger.query);
        Self {
            kind: MenuKind::Commands,
            line_index: trigger.line_index,
            start_char: trigger.start_char,
            end_char: trigger.end_char,
            query: trigger.query.clone(),
            selection,
            scroll_offset: None,
            pending_file_request: None,
        }
    }

    pub fn files(paths: Vec<String>, trigger: &InlineTrigger) -> Self {
        Self {
            kind: MenuKind::Files,
            line_index: trigger.line_index,
            start_char: trigger.start_char,
            end_char: trigger.end_char,
            query: trigger.query.clone(),
            selection: Selection::new(paths),
            scroll_offset: None,
            pending_file_request: None,
        }
    }

    pub fn update_trigger(&mut self, trigger: &InlineTrigger) {
        if self.query != trigger.query {
            self.scroll_offset = None;
        }
        self.line_index = trigger.line_index;
        self.start_char = trigger.start_char;
        self.end_char = trigger.end_char;
        self.query = trigger.query.clone();
        if self.kind == MenuKind::Commands {
            self.selection.set_filter(&trigger.query);
        }
    }

    pub fn replace_items(&mut self, items: Vec<String>) {
        let selected = self.selection.selected_item().map(str::to_owned);
        let mut selection = Selection::new(items);
        if self.kind == MenuKind::Commands {
            selection.set_filter(&self.query);
        }
        let position = selected.as_deref().and_then(|selected| {
            selection
                .visible()
                .into_iter()
                .position(|(_, item)| item == selected)
        });
        if let Some(position) = position {
            selection.select_position(position);
        } else {
            self.scroll_offset = None;
        }
        self.selection = selection;
    }

    pub fn move_up(&mut self) {
        self.selection.move_up();
        self.scroll_offset = None;
    }

    pub fn move_down(&mut self) {
        self.selection.move_down();
        self.scroll_offset = None;
    }

    pub fn select_position(&mut self, position: usize) {
        self.selection.select_position(position);
        self.scroll_offset = None;
    }
}

pub fn detect_trigger(editor: &Editor) -> Option<InlineTrigger> {
    let (line_index, cursor_col) = editor.cursor();
    let line = editor.lines().get(line_index)?;
    let chars: Vec<char> = line.chars().collect();
    let cursor = cursor_col.min(chars.len());

    if line_index == 0
        && cursor > 0
        && chars.first() == Some(&'/')
        && chars
            .get(..cursor)
            .is_some_and(|prefix| !prefix.iter().any(|ch| ch.is_whitespace()))
    {
        let query: String = chars.get(1..cursor).unwrap_or_default().iter().collect();
        return Some(InlineTrigger {
            kind: MenuKind::Commands,
            line_index: 0,
            start_char: 0,
            end_char: cursor,
            query,
        });
    }

    let mut pos = cursor;
    while pos > 0 {
        let Some(&ch) = chars.get(pos - 1) else {
            break;
        };
        if ch.is_whitespace() {
            break;
        }
        if ch == '@' {
            let at_idx = pos - 1;
            let preceded_by_boundary = at_idx == 0
                || chars
                    .get(at_idx - 1)
                    .is_some_and(|prev| prev.is_whitespace());
            if preceded_by_boundary {
                let query: String = chars
                    .get(at_idx + 1..cursor)
                    .unwrap_or_default()
                    .iter()
                    .collect();
                return Some(InlineTrigger {
                    kind: MenuKind::Files,
                    line_index,
                    start_char: at_idx,
                    end_char: cursor,
                    query,
                });
            }
            break;
        }
        pos -= 1;
    }
    None
}
