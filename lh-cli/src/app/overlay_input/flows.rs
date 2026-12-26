use lh_core::api::session::SessionProblem;

use crate::ui::{RowMove, StatusBannerTone, TextScroll};
use crate::{
    app::{
        effect::Effect,
        state::{AppState, Overlay, SessionState, ToastKind},
    },
    keymap::Action,
    search_list::edit_text,
    terminal::Key,
    tree::RewindAction,
};

pub(super) fn handle_help(
    state: &mut AppState,
    mut scroll: TextScroll,
    key: Key,
    is_interrupt: bool,
) -> Vec<Effect> {
    if is_interrupt || matches!(key, Key::Esc) {
        return Vec::new();
    }
    scroll.handle_key(key);
    state.push_overlay(Overlay::Help { scroll });
    Vec::new()
}

pub(super) fn handle_skills(
    state: &mut AppState,
    mut view: Box<crate::skills::SkillsView>,
    key: Key,
    action: Option<Action>,
) -> Vec<Effect> {
    match key {
        Key::Esc => return Vec::new(),
        Key::Enter => {
            let usable = view.selected_row().filter(|row| row.is_usable);
            if let Some(row) = usable
                && let Some(session) = state.active_session_mut()
            {
                session.menu = None;
                session.composer.set_text(&format!("{} ", row.name));
                return Vec::new();
            }
        }
        _ => view.list.handle_key(key, action),
    }
    state.push_overlay(Overlay::Skills(view));
    Vec::new()
}

pub(super) fn handle_context(
    state: &mut AppState,
    report: Box<lh_core::api::session::ContextReport>,
    totals: Option<lh_core::api::session::UsageTotals>,
    mut scroll: TextScroll,
    key: Key,
    is_interrupt: bool,
) -> Vec<Effect> {
    if is_interrupt || matches!(key, Key::Esc | Key::Enter) {
        return Vec::new();
    }
    scroll.handle_key(key);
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
    mut scroll: TextScroll,
    key: Key,
    is_interrupt: bool,
) -> Vec<Effect> {
    if is_interrupt || matches!(key, Key::Esc | Key::Enter) {
        return Vec::new();
    }
    scroll.handle_key(key);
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
    overlay.scroll.handle_key(key);
    state.push_overlay(Overlay::Btw(overlay));
    Vec::new()
}

pub(super) fn handle_session_picker(
    state: &mut AppState,
    mut picker: crate::sessions::SessionPicker,
    key: Key,
    action: Option<Action>,
) -> Vec<Effect> {
    match key {
        Key::Esc => return Vec::new(),
        Key::Enter => {
            if let Some(listing) = picker.selected() {
                let id = listing.id.as_str().to_owned();
                match listing.problem {
                    None | Some(SessionProblem::Busy) => {
                        state.push_overlay(Overlay::SessionPicker(picker));
                        return vec![Effect::OpenSession { id }];
                    }
                    Some(problem) => {
                        let reason = format!("{id} {}", crate::sessions::unreadable_title(problem));
                        picker.notice = Some((reason, StatusBannerTone::Error));
                    }
                }
            }
        }
        _ => {
            picker.notice = None;
            picker.list.handle_key(key, action);
        }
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
    match key {
        Key::Esc if tree.search_editor.is_empty() => return Vec::new(),
        Key::Esc => tree.clear_search(),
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
        Key::Char('/') if tree.search_editor.is_empty() => {}
        Key::Enter if state.active_session().is_some_and(SessionState::is_working) => {
            state.set_toast(rust_i18n::t!("app.wait_for_turn"), ToastKind::Warning);
        }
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
        _ => {
            if edit_text(&mut tree.search_editor, key, action) {
                tree.sync_search();
            }
        }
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
        if let Some(inline) = editor.active_editor_mut() {
            edit_text(inline, key, action);
        }
        state.push_overlay(Overlay::Plan(Box::new(editor)));
        return Vec::new();
    }
    let outcome = match key {
        Key::Esc => editor.cancel(),
        Key::Enter => {
            editor.start_edit();
            crate::plans::PlanOutcome::None
        }
        Key::Char(' ') => editor.cycle_status(),
        Key::Char('p') => editor.cycle_priority(),
        Key::Char('a') => editor.add_entry(),
        Key::Char('d') => editor.remove_entry(),
        _ => {
            if let Some(movement) = RowMove::from_key(key) {
                editor.move_rows(movement);
            }
            crate::plans::PlanOutcome::None
        }
    };
    finish_plan(state, editor, outcome)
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
