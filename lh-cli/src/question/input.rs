use lh_core::QuestionAnswer;

use super::view::{QuestionFocus, QuestionInputOutcome, QuestionView};
use crate::{composer::Editor, keymap::Action, terminal::Key, ui::is_approval_in_grace};

pub fn handle_question_paste(view: &mut QuestionView, text: &str) {
    if view.is_in_review() {
        return;
    }
    let single_line = text.replace("\r\n", "\n").replace(['\r', '\n'], " ");
    if matches!(view.focus, QuestionFocus::Options) {
        if view
            .current_entry()
            .is_some_and(|entry| entry.item.allow_freeform)
        {
            view.enter_custom_answer();
        } else if view
            .current_entry()
            .is_some_and(|entry| entry.has_options())
        {
            view.open_note();
        }
    }
    view.insert_text(&single_line);
}

pub fn handle_question_click(
    view: &mut QuestionView,
    index: usize,
    opened_at_ms: u64,
    now_ms: u64,
) -> QuestionInputOutcome {
    if is_approval_in_grace(opened_at_ms, now_ms) && view.will_commit_immediately(index) {
        if let Some(entry) = view.current_entry_mut() {
            entry.cursor = index.min(entry.row_count().saturating_sub(1));
        }
        return QuestionInputOutcome::Pending;
    }
    view.focus = QuestionFocus::Options;
    view.activate_row(index)
}

pub fn handle_question_key(
    view: &mut QuestionView,
    key: Key,
    action: Option<Action>,
    opened_at_ms: u64,
    now_ms: u64,
) -> QuestionInputOutcome {
    if matches!(action, Some(Action::Interrupt)) {
        return QuestionInputOutcome::Answer(QuestionAnswer::Cancelled);
    }
    if matches!(key, Key::Esc) {
        return view.leave_editor_or_cancel();
    }
    if view.is_editing_text() {
        if let Some(editor) = view.active_editor_mut()
            && apply_editor_key(editor, key, action)
        {
            return QuestionInputOutcome::Pending;
        }
        match key {
            Key::Up => view.scroll_up(1),
            Key::Down => view.scroll_down(1),
            Key::PageUp => view.scroll_up(6),
            Key::PageDown => view.scroll_down(6),
            Key::Tab => match view.focus {
                QuestionFocus::CustomAnswer => view.toggle_custom_answer(),
                QuestionFocus::Note => view.close_note(),
                QuestionFocus::Options => {}
            },
            Key::Backspace => view.backspace(),
            Key::Ctrl('u') => view.clear_input(),
            Key::Char(ch) => view.insert_text(&ch.to_string()),
            Key::Enter => return view.confirm(),
            _ => {}
        }
        return QuestionInputOutcome::Pending;
    }

    if is_approval_in_grace(opened_at_ms, now_ms) && is_immediate_commit_key(view, &key) {
        return QuestionInputOutcome::Pending;
    }

    if view.is_in_review() {
        match key {
            Key::Left | Key::BackTab => view.prev_tab(),
            Key::Up => view.move_up(),
            Key::Down => view.move_down(),
            Key::PageUp => view.scroll_up(6),
            Key::PageDown => view.scroll_down(6),
            Key::Enter => return view.confirm(),
            Key::Char(ch) => return view.quick_select(ch),
            _ => {}
        }
        return QuestionInputOutcome::Pending;
    }

    let has_tabs = !view.hide_submit_tab();
    match key {
        Key::Left if has_tabs => view.prev_tab(),
        Key::Right if has_tabs => view.next_tab(),
        Key::BackTab if has_tabs => view.prev_tab(),
        Key::Up | Key::Left => view.move_up(),
        Key::Down | Key::Right => view.move_down(),
        Key::PageUp => view.scroll_up(6),
        Key::PageDown => view.scroll_down(6),
        Key::Tab => view.toggle_custom_answer(),
        Key::Char('n') | Key::Char('N') => view.open_note(),
        Key::Char(' ') => view.toggle_current_choice(),
        Key::Enter => return view.confirm(),
        Key::Char(ch) => return view.quick_select(ch),
        _ => {}
    }
    QuestionInputOutcome::Pending
}

fn is_immediate_commit_key(view: &QuestionView, key: &Key) -> bool {
    if view.is_in_review() {
        return matches!(key, Key::Enter | Key::Char('1'..='2'));
    }
    if !view.hide_submit_tab() {
        return false;
    }
    match key {
        Key::Enter => view
            .current_entry()
            .is_some_and(|entry| entry.cursor < entry.item.options.len()),
        Key::Char(ch @ '1'..='9') => {
            let idx = ch.to_digit(10).unwrap_or(0).saturating_sub(1) as usize;
            view.current_entry()
                .is_some_and(|entry| idx < entry.item.options.len())
        }
        _ => false,
    }
}

fn apply_editor_key(editor: &mut Editor, key: Key, action: Option<Action>) -> bool {
    match (key, action) {
        (Key::Left, _) | (_, Some(Action::CursorLeft)) => editor.move_left(),
        (Key::Right, _) | (_, Some(Action::CursorRight)) => editor.move_right(),
        (Key::Home, _) | (_, Some(Action::CursorHome)) => editor.move_home(),
        (Key::End, _) | (_, Some(Action::CursorEnd)) => editor.move_end(),
        (Key::Delete, _) | (_, Some(Action::DeleteForward)) => editor.delete_forward(),
        (_, Some(Action::CursorWordLeft)) => editor.move_word_left(),
        (_, Some(Action::CursorWordRight)) => editor.move_word_right(),
        (_, Some(Action::DeleteWordBackward)) => editor.delete_word_backward(),
        (_, Some(Action::DeleteWordForward)) => editor.delete_word_forward(),
        (_, Some(Action::KillLineBackward)) => editor.kill_to_start(),
        (_, Some(Action::KillLineForward)) => editor.kill_to_end(),
        _ => return false,
    }
    true
}
