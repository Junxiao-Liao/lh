use super::{
    effort::index_to_effort_value,
    model_effort::{ModelEffortCommit, ModelEffortPicker, ModelEffortStage},
};
use crate::{composer::Editor, keymap::Action, terminal::Key};

#[derive(Clone, Debug, PartialEq)]
pub enum ModelEffortKeyOutcome {
    Consumed,
    Close,
    Commit(ModelEffortCommit),
    SkipAutoMode,
}

pub fn handle_model_effort_key(
    picker: &mut ModelEffortPicker,
    key: Key,
    action: Option<Action>,
) -> ModelEffortKeyOutcome {
    if key == Key::Ctrl('k') && picker.auto_mode_skip {
        return ModelEffortKeyOutcome::SkipAutoMode;
    }
    if key == Key::Esc {
        if picker.in_effort_stage() {
            picker.back_to_models();
            return ModelEffortKeyOutcome::Consumed;
        }
        return ModelEffortKeyOutcome::Close;
    }
    if key == Key::Ctrl('s') {
        picker.toggle_scope();
        return ModelEffortKeyOutcome::Consumed;
    }

    if picker.in_model_stage() {
        handle_model_stage_key(picker, key, action)
    } else {
        handle_effort_stage_key(picker, key, action)
    }
}

pub fn handle_model_effort_paste(picker: &mut ModelEffortPicker, text: &str) {
    let single_line = text.replace(['\r', '\n'], " ");
    if picker.in_effort_stage() {
        picker.effort_input(&single_line);
    } else {
        picker.filter_input(&single_line);
    }
}

pub fn select_model_row(picker: &mut ModelEffortPicker, index: usize) -> bool {
    let was_selected = picker.in_model_stage() && picker.selection.selected_position() == index;
    picker.numeric_mode = false;
    picker.stage = ModelEffortStage::ChooseModel;
    picker.selection.select_position(index);
    was_selected
}

pub fn select_effort_option(picker: &mut ModelEffortPicker, index: usize) {
    picker.stage = ModelEffortStage::ChooseEffort;
    let levels = picker.highlighted_levels();
    picker.set_effort(index_to_effort_value(index, &levels));
}

fn handle_model_stage_key(
    picker: &mut ModelEffortPicker,
    key: Key,
    action: Option<Action>,
) -> ModelEffortKeyOutcome {
    if handle_inline_editor_key(&mut picker.search_editor, key, action) {
        picker.sync_filter();
        return ModelEffortKeyOutcome::Consumed;
    }
    match key {
        Key::Up => picker.move_up(),
        Key::Down | Key::Tab => picker.move_down(),
        Key::BackTab => picker.move_up(),
        Key::PageUp => picker.move_page_up(),
        Key::PageDown => picker.move_page_down(),
        Key::Backspace => picker.filter_backspace(),
        Key::Ctrl('u') => {
            picker.search_editor.clear();
            picker.sync_filter();
        }
        Key::Enter => {
            if picker.advance_to_effort_for_commit() {
                return ModelEffortKeyOutcome::Consumed;
            }
            if let Some(commit) = picker.commit() {
                return ModelEffortKeyOutcome::Commit(commit);
            }
        }
        Key::Char(character) => picker.filter_input(&character.to_string()),
        _ => return ModelEffortKeyOutcome::Consumed,
    }
    ModelEffortKeyOutcome::Consumed
}

fn handle_effort_stage_key(
    picker: &mut ModelEffortPicker,
    key: Key,
    action: Option<Action>,
) -> ModelEffortKeyOutcome {
    if picker.numeric_mode && handle_inline_editor_key(&mut picker.effort_editor, key, action) {
        picker.sync_effort_from_editor();
        return ModelEffortKeyOutcome::Consumed;
    }
    match key {
        Key::Left | Key::Up if !picker.numeric_mode => picker.step_effort_left(),
        Key::Right | Key::Down if !picker.numeric_mode => picker.step_effort_right(),
        Key::Enter => {
            if let Some(commit) = picker.commit() {
                return ModelEffortKeyOutcome::Commit(commit);
            }
        }
        Key::Backspace => picker.effort_backspace(),
        Key::Ctrl('u') => {
            picker.effort_editor.clear();
            picker.sync_effort_from_editor();
        }
        Key::Char(character) if character.is_ascii_digit() || character == '.' => {
            picker.effort_input(&character.to_string());
        }
        _ => return ModelEffortKeyOutcome::Consumed,
    }
    ModelEffortKeyOutcome::Consumed
}

fn handle_inline_editor_key(editor: &mut Editor, key: Key, action: Option<Action>) -> bool {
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
