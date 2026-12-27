use super::{editor::Editor, paste_pills::is_pill};
use crate::{keymap::Action, terminal::Key};

pub fn apply_editing_key(editor: &mut Editor, key: Key, action: Option<Action>) -> bool {
    if deletes_text(key, action) && editor.remove_selected_text() {
        return true;
    }
    match (key, action) {
        (Key::Left, _) | (_, Some(Action::CursorLeft)) => editor.move_left(),
        (Key::Right, _) | (_, Some(Action::CursorRight)) => editor.move_right(),
        (Key::Home, _) | (_, Some(Action::CursorHome)) => editor.move_home(),
        (Key::End, _) | (_, Some(Action::CursorEnd)) => editor.move_end(),
        (Key::Delete, _) | (_, Some(Action::DeleteForward)) => editor.delete_forward(),
        (_, Some(Action::CursorWordLeft)) => editor.move_word_left(),
        (_, Some(Action::CursorWordRight)) => editor.move_word_right(),
        (_, Some(Action::CursorBufferStart)) => editor.move_buffer_start(),
        (_, Some(Action::CursorBufferEnd)) => editor.move_buffer_end(),
        (Key::CtrlBackspace | Key::AltBackspace | Key::Ctrl('w') | Key::Ctrl('h'), _)
        | (_, Some(Action::DeleteWordBackward)) => editor.delete_word_backward(),
        (Key::CtrlDelete | Key::AltDelete | Key::Alt('d') | Key::Alt('D'), _)
        | (_, Some(Action::DeleteWordForward)) => editor.delete_word_forward(),
        (_, Some(Action::Undo)) => editor.undo(),
        (_, Some(Action::Redo)) => editor.redo(),
        _ => return false,
    }
    editor.unselect_text();
    true
}

fn deletes_text(key: Key, action: Option<Action>) -> bool {
    matches!(
        key,
        Key::Delete
            | Key::CtrlBackspace
            | Key::AltBackspace
            | Key::CtrlDelete
            | Key::AltDelete
            | Key::Ctrl('w' | 'h')
            | Key::Alt('d' | 'D')
    ) || matches!(
        action,
        Some(Action::DeleteForward | Action::DeleteWordBackward | Action::DeleteWordForward)
    )
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn continues_run(anchor: char, ch: char) -> bool {
    !ch.is_whitespace()
        && !is_pill(anchor)
        && !is_pill(ch)
        && is_word_char(ch) == is_word_char(anchor)
}

pub(super) fn word_boundary_left(characters: &[char], offset: usize) -> usize {
    let mut pos = offset.min(characters.len());
    while pos > 0 && characters.get(pos - 1).is_some_and(|ch| ch.is_whitespace()) {
        pos -= 1;
    }
    let Some(&anchor) = pos.checked_sub(1).and_then(|idx| characters.get(idx)) else {
        return 0;
    };
    if is_pill(anchor) {
        return pos - 1;
    }
    while pos > 0
        && characters
            .get(pos - 1)
            .is_some_and(|ch| continues_run(anchor, *ch))
    {
        pos -= 1;
    }
    pos
}

pub(super) fn word_boundary_right(characters: &[char], offset: usize) -> usize {
    let mut pos = offset.min(characters.len());
    if let Some(&anchor) = characters.get(pos)
        && !anchor.is_whitespace()
    {
        pos += 1;
        while characters
            .get(pos)
            .is_some_and(|ch| continues_run(anchor, *ch))
        {
            pos += 1;
        }
    }
    while characters.get(pos).is_some_and(|ch| ch.is_whitespace()) {
        pos += 1;
    }
    pos
}
