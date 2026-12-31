use super::queue::{RequestFocus, UserRequest};
use crate::{
    app::{effect::Effect, state::AppState},
    approval::ApprovalView,
    keymap::Action,
    question::{
        QuestionInputOutcome, handle_question_click, handle_question_key, handle_question_paste,
    },
    terminal::Key,
};

const PAGE_ROWS: usize = 6;

enum KeyOutcome {
    Kept,
    Answered,
    Declined,
    ForDraft,
}

pub fn handle_request_key(state: &mut AppState, key: Key) -> Option<Vec<Effect>> {
    let now = crate::engine::unix_ms();
    let focus = state.request_focus(now)?;
    let action = state.keymap.resolve(key);
    if matches!(action, Some(Action::Interrupt)) {
        decline(state, now);
        return Some(Vec::new());
    }
    if focus != RequestFocus::Ready {
        state.user_requests.restart_grace(now);
    }
    if focus == RequestFocus::Elsewhere {
        let completing = state
            .active_session()
            .is_some_and(|session| session.menu.is_some());
        if key != Key::Esc || completing {
            return None;
        }
        turn_to_request(state, now);
        return Some(Vec::new());
    }
    if matches!(action, Some(Action::ToggleBrief)) {
        return None;
    }
    let ready = focus == RequestFocus::Ready;
    let outcome = match state.user_requests.current_mut()? {
        UserRequest::Approval(view) => approval_key(view, key, ready),
        UserRequest::Question { view, .. } => match handle_question_key(view, key, action, ready) {
            QuestionInputOutcome::Pending => KeyOutcome::Kept,
            QuestionInputOutcome::NotHandled => KeyOutcome::ForDraft,
            QuestionInputOutcome::Answer(answer) => {
                answer_question(state, answer, now);
                return Some(Vec::new());
            }
        },
    };
    match outcome {
        KeyOutcome::Kept => Some(Vec::new()),
        KeyOutcome::Answered => {
            confirm_approval(state, now);
            Some(Vec::new())
        }
        KeyOutcome::Declined => {
            decline(state, now);
            Some(Vec::new())
        }
        KeyOutcome::ForDraft => {
            state.user_requests.draft_left = false;
            state.user_requests.restart_grace(now);
            None
        }
    }
}

fn turn_to_request(state: &mut AppState, now: u64) {
    state.footer.exit();
    state.user_requests.turn_to_request(now);
}

fn approval_key(view: &mut ApprovalView, key: Key, ready: bool) -> KeyOutcome {
    match key {
        Key::Esc => return KeyOutcome::Declined,
        Key::Enter if ready => return KeyOutcome::Answered,
        Key::Left => view.select(view.selected().saturating_sub(1)),
        Key::Right => view.select(view.selected() + 1),
        Key::Up => view.scroll = view.scroll.saturating_sub(1),
        Key::Down => view.scroll = view.scroll.saturating_add(1),
        Key::PageUp => view.scroll = view.scroll.saturating_sub(PAGE_ROWS),
        Key::PageDown => view.scroll = view.scroll.saturating_add(PAGE_ROWS),
        Key::Home => view.scroll = 0,
        Key::End => view.scroll = usize::MAX,
        Key::Char(' ') => {}
        Key::Char(character) => match character.to_digit(10).map(|digit| digit as usize) {
            Some(digit) if (1..=view.choice_count()).contains(&digit) => view.select(digit - 1),
            _ => return KeyOutcome::ForDraft,
        },
        Key::Backspace => return KeyOutcome::ForDraft,
        _ => {}
    }
    KeyOutcome::Kept
}

fn confirm_approval(state: &mut AppState, now: u64) {
    if let Some(UserRequest::Approval(view)) = state.user_requests.current_mut()
        && view.show_or_hide_script()
    {
        return;
    }
    if let Some(UserRequest::Approval(view)) = state.take_request(now) {
        view.answer_selected();
    }
}

fn answer_question(state: &mut AppState, answer: lh_core::api::tools::QuestionAnswer, now: u64) {
    if let Some(UserRequest::Question { reply, .. }) = state.take_request(now) {
        let _ = reply.send(answer);
    }
}

fn decline(state: &mut AppState, now: u64) {
    if let Some(request) = state.take_request(now) {
        request.decline();
    }
}

pub fn paste_into_request(state: &mut AppState, text: &str) -> bool {
    let now = crate::engine::unix_ms();
    let Some(focus) = state.request_focus(now) else {
        return false;
    };
    if focus == RequestFocus::Ready
        && let Some(UserRequest::Question { view, .. }) = state.user_requests.current_mut()
        && handle_question_paste(view, text)
    {
        return true;
    }
    state.user_requests.draft_left = false;
    state.user_requests.restart_grace(now);
    false
}

pub fn choose_approval(state: &mut AppState, index: usize) {
    let now = crate::engine::unix_ms();
    turn_to_request(state, now);
    if let Some(UserRequest::Approval(view)) = state.user_requests.current_mut() {
        view.select(index);
        if view.show_or_hide_script() {
            return;
        }
        if state.user_requests.is_answerable(now) {
            confirm_approval(state, now);
        }
    }
}

pub fn choose_question_option(state: &mut AppState, index: usize) {
    let now = crate::engine::unix_ms();
    let answerable = state.user_requests.is_answerable(now);
    turn_to_request(state, now);
    let outcome = match state.user_requests.current_mut() {
        Some(UserRequest::Question { view, .. }) => handle_question_click(view, index, answerable),
        _ => return,
    };
    if let QuestionInputOutcome::Answer(answer) = outcome {
        answer_question(state, answer, now);
    }
}

pub fn open_question_tab(state: &mut AppState, index: usize) {
    if let Some(UserRequest::Question { view, .. }) = state.user_requests.current_mut() {
        view.go_to_tab(index);
    }
    turn_to_request(state, crate::engine::unix_ms());
}

pub fn edit_question_note(state: &mut AppState) {
    if let Some(UserRequest::Question { view, .. }) = state.user_requests.current_mut() {
        view.open_note();
    }
    turn_to_request(state, crate::engine::unix_ms());
}
