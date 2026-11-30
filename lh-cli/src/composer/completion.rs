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
    pub selection: Selection,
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
            selection,
        }
    }

    pub fn files(paths: Vec<String>, trigger: &InlineTrigger) -> Self {
        let mut selection = Selection::new(paths);
        selection.set_filter(&trigger.query);
        Self {
            kind: MenuKind::Files,
            line_index: trigger.line_index,
            start_char: trigger.start_char,
            end_char: trigger.end_char,
            selection,
        }
    }

    pub fn update_trigger(&mut self, trigger: &InlineTrigger) {
        self.line_index = trigger.line_index;
        self.start_char = trigger.start_char;
        self.end_char = trigger.end_char;
        self.selection.set_filter(&trigger.query);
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
        && !chars[..cursor].iter().any(|ch| ch.is_whitespace())
    {
        let query: String = chars[1..cursor].iter().collect();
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
        let ch = chars[pos - 1];
        if ch.is_whitespace() {
            break;
        }
        if ch == '@' {
            let at_idx = pos - 1;
            let preceded_by_boundary = at_idx == 0 || chars[at_idx - 1].is_whitespace();
            if preceded_by_boundary {
                let query: String = chars[at_idx + 1..cursor].iter().collect();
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
