use rust_i18n::t;

use super::handle_inline_editor_key;
use crate::{
    app::{
        effect::Effect,
        state::{AppState, Overlay, ToastKind},
    },
    keymap::Action,
    terminal::Key,
    tree::RewindAction,
};

pub(super) fn handle_help(
    state: &mut AppState,
    mut scroll: usize,
    key: Key,
    is_interrupt: bool,
) -> Vec<Effect> {
    if is_interrupt || matches!(key, Key::Esc) {
        return Vec::new();
    }
    scroll = scroll_text_key(scroll, key);
    state.push_overlay(Overlay::Help { scroll });
    Vec::new()
}

pub(super) fn handle_skills(
    state: &mut AppState,
    mut view: Box<crate::skills::SkillsView>,
    key: Key,
    is_interrupt: bool,
) -> Vec<Effect> {
    if is_interrupt || matches!(key, Key::Esc) {
        return Vec::new();
    }
    if matches!(
        key,
        Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End
    ) {
        view.clear_notice();
    }
    match key {
        Key::Up => view.move_up(),
        Key::Down => view.move_down(),
        Key::PageUp => view.move_page_up(8),
        Key::PageDown => view.move_page_down(8),
        Key::Home => {
            view.select(0);
            view.scroll_offset = None;
        }
        Key::End => {
            view.select(view.rows.len().saturating_sub(1));
            view.scroll_offset = None;
        }
        Key::Enter => {
            if let Some(invocation) = view.selected_invocation().map(str::to_owned) {
                if let Some(session) = state.active_session_mut() {
                    session.menu = None;
                    session.composer.set_text(&format!("{invocation} "));
                }
                return Vec::new();
            }
            if let Some(reason) = view
                .selected_row()
                .and_then(|row| row.unavailable_reason.clone())
            {
                view.set_notice(reason, false);
            }
        }
        Key::Char('r') | Key::Char('R') => {
            view.set_notice(t!("skills.refreshing").to_string(), true);
            state.push_overlay(Overlay::Skills(view));
            return vec![Effect::RefreshSkills];
        }
        _ => {}
    }
    state.push_overlay(Overlay::Skills(view));
    Vec::new()
}

pub(super) fn handle_context(
    state: &mut AppState,
    report: Box<lh_core::api::session::ContextReport>,
    totals: Option<lh_core::api::session::UsageTotals>,
    mut scroll: usize,
    key: Key,
    is_interrupt: bool,
) -> Vec<Effect> {
    if is_interrupt || matches!(key, Key::Esc | Key::Enter) {
        return Vec::new();
    }
    scroll = scroll_text_key(scroll, key);
    state.push_overlay(Overlay::Context {
        report,
        totals,
        scroll,
    });
    Vec::new()
}

pub(super) fn handle_task_output(
    state: &mut AppState,
    task: crate::tasks::TaskOutput,
    mut scroll: usize,
    key: Key,
    is_interrupt: bool,
) -> Vec<Effect> {
    if is_interrupt || matches!(key, Key::Esc | Key::Enter) {
        return Vec::new();
    }
    scroll = scroll_text_key(scroll, key);
    state.push_overlay(Overlay::TaskOutput { task, scroll });
    Vec::new()
}

pub(super) fn handle_btw(
    state: &mut AppState,
    mut overlay: Box<crate::btw::BtwOverlay>,
    key: Key,
    is_interrupt: bool,
) -> Vec<Effect> {
    if is_interrupt || matches!(key, Key::Esc) {
        overlay.close();
        return Vec::new();
    }
    match key {
        Key::Up => overlay.scroll_up(),
        Key::Down => overlay.scroll_down(),
        Key::PageUp => overlay.scroll = overlay.scroll.saturating_sub(10),
        Key::PageDown => overlay.scroll = overlay.scroll.saturating_add(10),
        Key::Home => overlay.scroll = 0,
        _ => {}
    }
    state.push_overlay(Overlay::Btw(overlay));
    Vec::new()
}

pub(super) fn handle_session_picker(
    state: &mut AppState,
    mut picker: crate::sessions::SessionPicker,
    key: Key,
    action: Option<Action>,
    is_interrupt: bool,
) -> Vec<Effect> {
    if is_interrupt || matches!(key, Key::Esc) {
        return Vec::new();
    }
    if handle_inline_editor_key(&mut picker.search_editor, key, action) {
        picker.sync_filter();
        state.push_overlay(Overlay::SessionPicker(picker));
        return Vec::new();
    }
    match key {
        Key::Up => picker.move_up(),
        Key::Down => picker.move_down(),
        Key::PageUp => picker.move_page_up(),
        Key::PageDown => picker.move_page_down(),
        Key::Enter => {
            if let Some(listing) = picker.selected() {
                let id = listing.id.as_str().to_owned();
                return vec![Effect::OpenSession { id }];
            }
        }
        Key::Char(character) => {
            picker.search_editor.insert_char(character);
            picker.sync_filter();
        }
        Key::Backspace => {
            picker.search_editor.backspace();
            picker.sync_filter();
        }
        _ => {}
    }
    state.push_overlay(Overlay::SessionPicker(picker));
    Vec::new()
}

pub(super) fn handle_tree(
    state: &mut AppState,
    mut tree: Box<crate::tree::TreeState>,
    key: Key,
    action: Option<Action>,
    is_interrupt: bool,
) -> Vec<Effect> {
    if is_interrupt {
        return Vec::new();
    }
    if tree.search_active {
        match key {
            Key::Esc => tree.clear_search(),
            Key::Enter => tree.confirm_search(),
            Key::Up => tree.move_up(),
            Key::Down => tree.move_down(),
            Key::Backspace => {
                tree.search_editor.backspace();
                tree.sync_search();
            }
            Key::Char(ch) => {
                tree.search_editor.insert_char(ch);
                tree.sync_search();
            }
            _ => {
                if handle_inline_editor_key(&mut tree.search_editor, key, action) {
                    tree.sync_search();
                }
            }
        }
        state.push_overlay(Overlay::Tree(tree));
        return Vec::new();
    }
    match key {
        Key::Esc => {
            if !tree.search_editor.text().is_empty() {
                tree.clear_search();
                state.push_overlay(Overlay::Tree(tree));
            }
            return Vec::new();
        }
        Key::Up => tree.move_up(),
        Key::Down => tree.move_down(),
        Key::PageUp => tree.page_up(10),
        Key::PageDown => tree.page_down(10),
        Key::Home => tree.page_up(usize::MAX),
        Key::End => tree.page_down(usize::MAX),
        Key::Left => tree.fold_or_parent(),
        Key::Right => tree.unfold_or_child(),
        Key::Tab => tree.cycle_filter_next(),
        Key::BackTab => tree.cycle_filter_prev(),
        Key::Char('/') => tree.start_search(),
        Key::Enter => {
            if let Some(node) = tree.selected_node() {
                let session = state.active_id.clone();
                match &node.rewind {
                    RewindAction::EditUser { parent, prefill } => {
                        return vec![Effect::Rewind {
                            session,
                            ordinal: *parent,
                            prefill: Some(prefill.clone()),
                        }];
                    }
                    RewindAction::RewindTo(ordinal) => {
                        return vec![Effect::Rewind {
                            session,
                            ordinal: Some(*ordinal),
                            prefill: None,
                        }];
                    }
                    RewindAction::Unavailable(reason) => {
                        state.set_toast(*reason, ToastKind::Warning);
                    }
                }
            }
        }
        _ => {}
    }
    state.push_overlay(Overlay::Tree(tree));
    Vec::new()
}

pub(super) fn handle_plan(
    state: &mut AppState,
    mut editor: crate::plans::PlanEditor,
    key: Key,
    action: Option<Action>,
) -> Vec<Effect> {
    if editor.edit.is_some() {
        if matches!(key, Key::Esc) {
            editor.cancel();
            state.push_overlay(Overlay::Plan(Box::new(editor)));
            return Vec::new();
        }
        if matches!(key, Key::Enter) {
            let outcome = editor.confirm_edit();
            return finish_plan(state, editor, outcome);
        }
        if let Some(inline) = editor.active_editor_mut()
            && handle_inline_editor_key(inline, key, action)
        {
            state.push_overlay(Overlay::Plan(Box::new(editor)));
            return Vec::new();
        }
        match key {
            Key::Backspace => editor.edit_backspace(),
            Key::Char(character) => editor.edit_input(&character.to_string()),
            _ => {}
        }
        state.push_overlay(Overlay::Plan(Box::new(editor)));
        return Vec::new();
    }
    let outcome = match key {
        Key::Esc => editor.cancel(),
        Key::Up => {
            editor.move_up();
            crate::plans::PlanOutcome::None
        }
        Key::Down => {
            editor.move_down();
            crate::plans::PlanOutcome::None
        }
        Key::PageUp => {
            editor.move_page_up();
            crate::plans::PlanOutcome::None
        }
        Key::PageDown => {
            editor.move_page_down();
            crate::plans::PlanOutcome::None
        }
        Key::Enter => {
            editor.start_edit();
            crate::plans::PlanOutcome::None
        }
        Key::Char(' ') => editor.cycle_status(),
        Key::Char('p') => editor.cycle_priority(),
        Key::Char('a') => editor.add_entry(),
        Key::Char('d') => editor.remove_entry(),
        _ => crate::plans::PlanOutcome::None,
    };
    finish_plan(state, editor, outcome)
}

fn scroll_text_key(scroll: usize, key: Key) -> usize {
    match key {
        Key::Up => scroll.saturating_sub(1),
        Key::Down => scroll.saturating_add(1),
        Key::PageUp => scroll.saturating_sub(10),
        Key::PageDown => scroll.saturating_add(10),
        Key::Home => 0,
        _ => scroll,
    }
}

fn finish_plan(
    state: &mut AppState,
    editor: crate::plans::PlanEditor,
    outcome: crate::plans::PlanOutcome,
) -> Vec<Effect> {
    match outcome {
        crate::plans::PlanOutcome::Write(entries) => {
            let session = state.active_id.clone();
            state.push_overlay(Overlay::Plan(Box::new(editor)));
            vec![Effect::WritePlan { session, entries }]
        }
        crate::plans::PlanOutcome::Close => Vec::new(),
        crate::plans::PlanOutcome::None => {
            state.push_overlay(Overlay::Plan(Box::new(editor)));
            Vec::new()
        }
    }
}
