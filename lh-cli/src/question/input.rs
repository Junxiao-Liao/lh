use super::view::{QuestionFocus, QuestionInputOutcome, QuestionView};
use crate::{keymap::Action, terminal::Key};

const PAGE_ROWS: usize = 6;

pub fn handle_question_paste(view: &mut QuestionView, text: &str) -> bool {
    view.keep_answers();
    if view.is_in_review() {
        return false;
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
            .is_some_and(super::view::QuestionEntryState::has_options)
        {
            view.open_note();
        }
    }
    view.insert_text(&single_line);
    true
}

pub fn handle_question_click(
    view: &mut QuestionView,
    index: usize,
    ready: bool,
) -> QuestionInputOutcome {
    view.keep_answers();
    view.focus = QuestionFocus::Options;
    if ready {
        return view.activate_row(index);
    }
    view.select_row(index);
    QuestionInputOutcome::Pending
}

pub fn handle_question_key(
    view: &mut QuestionView,
    key: Key,
    action: Option<Action>,
    ready: bool,
) -> QuestionInputOutcome {
    if matches!(key, Key::Esc) {
        return view.leave_editor_or_cancel();
    }
    view.keep_answers();
    match key {
        Key::Tab if view.can_switch_question() => view.next_tab(),
        Key::BackTab if view.can_switch_question() => view.prev_tab(),
        _ if view.is_editing_text() && ready => return edit_text(view, key, action),
        Key::Char(_) | Key::Backspace if view.is_editing_text() => {
            return QuestionInputOutcome::NotHandled;
        }
        Key::Up => view.move_up(),
        Key::Down => view.move_down(),
        Key::Left | Key::Right if view.is_in_review() => {
            view.select_row(usize::from(key == Key::Right));
        }
        Key::Left if view.can_switch_question() && matches!(view.focus, QuestionFocus::Options) => {
            view.prev_tab();
        }
        Key::Right
            if view.can_switch_question() && matches!(view.focus, QuestionFocus::Options) =>
        {
            view.next_tab();
        }
        Key::Home => view.focus_boundary(false),
        Key::End => view.focus_boundary(true),
        Key::PageUp => view.scroll_up(PAGE_ROWS),
        Key::PageDown => view.scroll_down(PAGE_ROWS),
        Key::Enter if ready => return view.confirm(),
        Key::Char(' ') if ready => view.toggle_current_choice(),
        Key::Char(' ') => {}
        Key::Char('n' | 'N') if ready && !view.is_in_review() => view.open_note(),
        Key::Char(character) => {
            let index = character
                .to_digit(10)
                .and_then(|digit| (digit as usize).checked_sub(1));
            if !index.is_some_and(|index| view.select_row(index)) {
                return QuestionInputOutcome::NotHandled;
            }
        }
        Key::Backspace => return QuestionInputOutcome::NotHandled,
        _ => {}
    }
    QuestionInputOutcome::Pending
}

fn edit_text(view: &mut QuestionView, key: Key, action: Option<Action>) -> QuestionInputOutcome {
    if let Some(editor) = view.active_editor_mut()
        && crate::composer::apply_editing_key(editor, key, action)
    {
        return QuestionInputOutcome::Pending;
    }
    match key {
        Key::Up
            if view
                .current_entry()
                .is_some_and(super::view::QuestionEntryState::has_options) =>
        {
            view.close_note();
            view.scroll_to_selection = true;
        }
        Key::PageUp => view.scroll_up(PAGE_ROWS),
        Key::PageDown => view.scroll_down(PAGE_ROWS),
        Key::Backspace => view.backspace(),
        Key::Char(character) => view.insert_text(&character.to_string()),
        Key::Enter => return view.confirm(),
        _ => {}
    }
    QuestionInputOutcome::Pending
}
