use lh_core::api::tools::{Answer, QuestionAnswer};
use tokio::sync::oneshot;

use crate::{
    app::{
        effect::Effect,
        state::{AppState, Overlay},
    },
    approval::ApprovalView,
    keymap::Action,
    question::{QuestionInputOutcome, QuestionView, handle_question_key},
    selection::Selection,
    terminal::Key,
    ui::{is_approval_commit_key, is_approval_in_grace},
};

pub(crate) fn prune_closed_interactions(state: &mut AppState) {
    state
        .pending_approvals
        .retain(|(_, answer)| !answer.is_closed());
    state
        .pending_questions
        .retain(|(_, answer)| !answer.is_closed());
    let had_approval = state
        .overlay_stack
        .iter()
        .any(|overlay| matches!(overlay, Overlay::Approval { .. }));
    let had_question = state
        .overlay_stack
        .iter()
        .any(|overlay| matches!(overlay, Overlay::Question { .. }));
    state.overlay_stack.retain(|overlay| match overlay {
        Overlay::Approval { answer, .. } => !answer.is_closed(),
        Overlay::Question { answer, .. } => !answer.is_closed(),
        _ => true,
    });
    let approval_removed = had_approval
        && !state
            .overlay_stack
            .iter()
            .any(|overlay| matches!(overlay, Overlay::Approval { .. }));
    let question_removed = had_question
        && !state
            .overlay_stack
            .iter()
            .any(|overlay| matches!(overlay, Overlay::Question { .. }));
    if approval_removed {
        finish_approval(state);
    }
    if question_removed {
        finish_question(state);
    }
}

pub(super) fn finish_approval(state: &mut AppState) {
    if let Some((view, answer)) = state.pending_approvals.pop_front() {
        let opened_at_ms = crate::engine::now_ms().0.max(0) as u64;
        state.push_overlay(Overlay::Approval {
            view,
            answer,
            scroll: 0,
            opened_at_ms,
        });
    }
}

pub(super) fn finish_question(state: &mut AppState) {
    if let Some((view, answer)) = state.pending_questions.pop_front() {
        let opened_at_ms = crate::engine::now_ms().0.max(0) as u64;
        state.push_overlay(Overlay::Question {
            view: Box::new(view),
            answer,
            opened_at_ms,
        });
    }
}

pub(super) fn handle_approval(
    state: &mut AppState,
    mut view: ApprovalView,
    answer: oneshot::Sender<Answer>,
    mut scroll: usize,
    opened_at_ms: u64,
    key: Key,
) -> Vec<Effect> {
    if matches!(state.keymap.resolve(key), Some(Action::Interrupt)) || matches!(key, Key::Esc) {
        let _ = answer.send(Answer::Reject);
        finish_approval(state);
        return Vec::new();
    }
    let now = crate::engine::now_ms().0.max(0) as u64;
    if is_approval_in_grace(opened_at_ms, now) && is_approval_commit_key(&key) {
        state.push_overlay(Overlay::Approval {
            view,
            answer,
            scroll,
            opened_at_ms,
        });
        return Vec::new();
    }
    match key {
        Key::Left => view.selection.move_up(),
        Key::Right => view.selection.move_down(),
        Key::Up => scroll = scroll.saturating_sub(1),
        Key::Down => scroll = scroll.saturating_add(1),
        Key::PageUp => scroll = scroll.saturating_sub(6),
        Key::PageDown => scroll = scroll.saturating_add(6),
        Key::Enter => {
            let _ = answer.send(view.answer());
            finish_approval(state);
            return Vec::new();
        }
        Key::Char(ch) => {
            if let Some(quick) = view.quick_answer(ch) {
                let _ = answer.send(quick);
                finish_approval(state);
                return Vec::new();
            }
        }
        _ => {}
    }
    state.push_overlay(Overlay::Approval {
        view,
        answer,
        scroll,
        opened_at_ms,
    });
    Vec::new()
}

pub(super) fn handle_question(
    state: &mut AppState,
    mut view: Box<QuestionView>,
    answer: oneshot::Sender<QuestionAnswer>,
    opened_at_ms: u64,
    key: Key,
    action: Option<Action>,
) -> Vec<Effect> {
    let now = crate::engine::now_ms().0.max(0) as u64;
    match handle_question_key(&mut view, key, action, opened_at_ms, now) {
        QuestionInputOutcome::Answer(reply) => {
            let _ = answer.send(reply);
            finish_question(state);
        }
        QuestionInputOutcome::Pending => {
            state.push_overlay(Overlay::Question {
                view,
                answer,
                opened_at_ms,
            });
        }
    }
    Vec::new()
}

pub(super) struct TrustOverlay {
    pub(super) name: String,
    pub(super) summary: String,
    pub(super) answer: oneshot::Sender<bool>,
    pub(super) selection: Selection,
    pub(super) scroll: usize,
}

pub(super) fn handle_trust(
    state: &mut AppState,
    mut overlay: TrustOverlay,
    key: Key,
) -> Vec<Effect> {
    if matches!(state.keymap.resolve(key), Some(Action::Interrupt)) || matches!(key, Key::Esc) {
        let _ = overlay.answer.send(false);
        return Vec::new();
    }
    match key {
        Key::Up | Key::Left => overlay.selection.move_up(),
        Key::Down | Key::Right => overlay.selection.move_down(),
        Key::PageUp => overlay.scroll = overlay.scroll.saturating_sub(6),
        Key::PageDown => overlay.scroll = overlay.scroll.saturating_add(6),
        Key::Enter => {
            let _ = overlay
                .answer
                .send(overlay.selection.selected_index() == Some(0));
            return Vec::new();
        }
        Key::Char('1') => {
            let _ = overlay.answer.send(true);
            return Vec::new();
        }
        Key::Char('2') | Key::Char('n') | Key::Char('N') => {
            let _ = overlay.answer.send(false);
            return Vec::new();
        }
        _ => {}
    }
    state.push_overlay(Overlay::Trust {
        name: overlay.name,
        summary: overlay.summary,
        answer: overlay.answer,
        selection: overlay.selection,
        scroll: overlay.scroll,
    });
    Vec::new()
}
