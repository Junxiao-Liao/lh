mod menu;

use lh_core::api::session::ChildSummary;
use rust_i18n::t;

pub(crate) use menu::{accept_menu_item, sync_inline_menu};

use crate::{
    app::{
        effect::Effect,
        overlay_input,
        session_event::footer_count,
        slash_command::{cycle_mode, execute_command, execute_command_with_typed},
        state::{AppState, SessionState, ToastKind},
    },
    commands,
    keymap::Action,
    tasks::{can_cancel, can_resume},
    terminal::{Input, Key, MouseAction},
};

const DOUBLE_ESC_WINDOW_MS: u64 = 500;
const DOUBLE_CTRL_C_WINDOW_MS: u64 = 2000;

pub(crate) fn handle_input(state: &mut AppState, input: Input) -> Vec<Effect> {
    match input {
        Input::Resize(width, height) => {
            state.width = width;
            state.height = height;
            Vec::new()
        }
        Input::Paste(text) => {
            state.last_empty_esc_ms = None;
            state.last_ctrl_c_ms = None;
            if state.has_overlay() {
                return overlay_input::handle_overlay_paste(state, &text);
            }
            if let Some(session) = state.active_session_mut() {
                session.composer.paste(&text);
                return sync_inline_menu(state);
            }
            Vec::new()
        }
        Input::Mouse(mouse) => {
            if state.has_overlay() {
                return overlay_input::handle_overlay_mouse(state, mouse.action);
            }
            match mouse.action {
                MouseAction::ScrollUp => {
                    if let Some(session) = state.active_session_mut() {
                        session.transcript.scroll_up(3);
                    }
                    Vec::new()
                }
                MouseAction::ScrollDown => {
                    if let Some(session) = state.active_session_mut() {
                        session.transcript.scroll_down(3);
                    }
                    Vec::new()
                }
                MouseAction::Down | MouseAction::Drag | MouseAction::Up | MouseAction::Move => {
                    Vec::new()
                }
            }
        }
        Input::Key(key) => {
            if key != Key::Esc {
                state.last_empty_esc_ms = None;
            }
            if !matches!(state.keymap.resolve(key), Some(Action::Interrupt)) {
                state.last_ctrl_c_ms = None;
            }
            if state.has_overlay() {
                overlay_input::handle_overlay(state, key)
            } else {
                handle_composer(state, key)
            }
        }
    }
}

pub(crate) fn handle_composer(state: &mut AppState, key: Key) -> Vec<Effect> {
    let action = state.keymap.resolve(key);

    if state.footer.focused {
        state.last_empty_esc_ms = None;
        let count = state.active_session().map_or(0, footer_count);
        if let Some(effects) = handle_footer_key(state, key, count) {
            return effects;
        }
    }

    if let Some(Action::ToggleBrief) = action {
        state.brief_mode = !state.brief_mode;
        let label = if state.brief_mode {
            t!("app.brief_mode").to_string()
        } else {
            t!("app.full_mode").to_string()
        };
        state.set_toast(label, ToastKind::Info);
        return Vec::new();
    }
    if let Some(Action::BackgroundTask) = action {
        let session = state.active_id.clone();
        return vec![Effect::BackgroundCommand { session }];
    }
    if let Some(Action::Interrupt) = action {
        return handle_ctrl_c(state);
    }
    if let Some(Action::CycleMode) = action {
        return cycle_mode(state);
    }
    if matches!(action, Some(Action::CursorDown))
        && let Some(session) = state.active_session()
        && session.menu.is_none()
        && session.composer.is_empty()
        && session.composer.at_last_line()
        && footer_count(session) > 0
    {
        let count = footer_count(session);
        state.footer.enter(count);
        return Vec::new();
    }
    if state
        .active_session()
        .is_some_and(|session| session.menu.is_some())
        && let Some(effects) = menu::handle_active_menu_key(state, key, action)
    {
        return effects;
    }
    if matches!(action, Some(Action::Submit)) {
        return submit_composer(state);
    }
    if matches!(action, Some(Action::Cancel)) {
        return handle_escape(state);
    }
    if let Key::Char(character) = key {
        if let Some(session) = state.active_session_mut() {
            session.composer.insert_char(character);
        }
        return sync_inline_menu(state);
    }
    if let Some(session) = state.active_session_mut() {
        apply_editor_action(session, action);
    }
    sync_inline_menu(state)
}

fn handle_footer_key(state: &mut AppState, key: Key, count: usize) -> Option<Vec<Effect>> {
    match key {
        Key::Esc => {
            state.footer.exit();
            Some(Vec::new())
        }
        Key::Up => {
            state.footer.move_up();
            Some(Vec::new())
        }
        Key::Down => {
            state.footer.move_down(count);
            Some(Vec::new())
        }
        Key::Enter => {
            let session = state.active_id.clone();
            let selection = state.footer.selection;
            let target = state.active_session().and_then(|session_state| {
                match session_state.tasks.get(selection) {
                    Some(task) => Some(Effect::LoadTaskOutput {
                        session: session.clone(),
                        task_id: task.task_id.clone(),
                    }),
                    None => session_state
                        .children
                        .get(selection.saturating_sub(session_state.tasks.len()))
                        .map(|child| Effect::OpenChildSession {
                            id: child.child_id.as_str().to_owned(),
                        }),
                }
            });
            if matches!(target, Some(Effect::OpenChildSession { .. })) {
                state.footer.exit();
            }
            Some(target.into_iter().collect())
        }
        Key::Char('r') => {
            let resume = selected_child(state)
                .filter(|child| can_resume(child))
                .map(|child| Effect::ResumeChild {
                    session: state.active_id.clone(),
                    child_id: child.child_id.clone(),
                });
            if resume.is_some() {
                state.footer.exit();
            }
            Some(resume.into_iter().collect())
        }
        Key::Char('x') => Some(
            selected_child(state)
                .filter(|child| can_cancel(child))
                .map(|child| Effect::CancelChild {
                    session: state.active_id.clone(),
                    child_id: child.child_id.clone(),
                })
                .into_iter()
                .collect(),
        ),
        _ => {
            state.footer.exit();
            None
        }
    }
}

fn selected_child(state: &AppState) -> Option<&ChildSummary> {
    let session = state.active_session()?;
    let index = state.footer.selection.checked_sub(session.tasks.len())?;
    session.children.get(index)
}

fn handle_ctrl_c(state: &mut AppState) -> Vec<Effect> {
    if state
        .active_session()
        .is_some_and(|session| session.menu.is_some())
    {
        if let Some(session) = state.active_session_mut() {
            session.menu = None;
        }
        return Vec::new();
    }
    let running = state.active_session().is_some_and(|session| {
        session.running_turn || session.turn_started_ms.is_some() || session.active_slash_runs > 0
    });
    if running {
        let now = crate::engine::now_ms().0.max(0) as u64;
        if state
            .last_ctrl_c_ms
            .is_some_and(|prev| now.saturating_sub(prev) <= DOUBLE_CTRL_C_WINDOW_MS)
        {
            state.last_ctrl_c_ms = None;
            return vec![Effect::Quit];
        }
        state.last_ctrl_c_ms = Some(now);
        let session = state.active_id.clone();
        state.set_toast(t!("app.interrupting_ctrl_c"), ToastKind::Info);
        return vec![Effect::Interrupt { session }];
    }
    let has_draft = state
        .active_session()
        .is_some_and(|session| !session.composer.is_empty());
    if has_draft {
        if let Some(session) = state.active_session_mut() {
            session.composer.clear_undoable();
        }
        state.set_toast(t!("app.draft_cleared"), ToastKind::Info);
        return Vec::new();
    }
    let now = crate::engine::now_ms().0.max(0) as u64;
    if state
        .last_ctrl_c_ms
        .is_some_and(|prev| now.saturating_sub(prev) <= DOUBLE_CTRL_C_WINDOW_MS)
    {
        state.last_ctrl_c_ms = None;
        return vec![Effect::Quit];
    }
    state.last_ctrl_c_ms = Some(now);
    state.set_toast(t!("app.ctrl_c_quit_hint"), ToastKind::Info);
    Vec::new()
}

fn handle_escape(state: &mut AppState) -> Vec<Effect> {
    if state.drag_selection.take().is_some() || state.screen_selection.take().is_some() {
        return Vec::new();
    }
    if let Some(parent) = state.view_stack.pop() {
        let current = state.active_id.clone();
        state.sessions.remove(&current);
        state.active_id = parent;
        state.child_view_generation = state.child_view_generation.wrapping_add(1);
        state.last_empty_esc_ms = None;
        return Vec::new();
    }
    let running = state.active_session().is_some_and(|session| {
        session.running_turn || session.turn_started_ms.is_some() || session.active_slash_runs > 0
    });
    if running {
        let session = state.active_id.clone();
        state.set_toast(t!("app.interrupting"), ToastKind::Info);
        return vec![Effect::Interrupt { session }];
    }
    let empty_composer = state
        .active_session()
        .is_some_and(|session| session.composer.is_empty());
    if !empty_composer {
        return Vec::new();
    }
    let now = crate::engine::now_ms().0.max(0) as u64;
    if state
        .last_empty_esc_ms
        .is_some_and(|previous| now.saturating_sub(previous) <= DOUBLE_ESC_WINDOW_MS)
    {
        state.last_empty_esc_ms = None;
        return execute_command(state, "tree", "");
    }
    state.last_empty_esc_ms = Some(now);
    if state
        .active_session()
        .is_some_and(|session| !session.transcript.is_empty())
    {
        state.set_toast(t!("app.esc_rewind_hint"), ToastKind::Info);
    }
    Vec::new()
}

fn apply_editor_action(session: &mut SessionState, action: Option<Action>) {
    let Some(action) = action else {
        return;
    };
    let editor = &mut session.composer;
    match action {
        Action::Newline => editor.newline(),
        Action::DeleteBackward => editor.backspace(),
        Action::DeleteForward => editor.delete_forward(),
        Action::DeleteWordBackward => editor.delete_word_backward(),
        Action::CursorLeft => editor.move_left(),
        Action::CursorRight => editor.move_right(),
        Action::CursorUp => {
            if editor.is_single_line() {
                editor.history_previous();
            } else if !editor.at_first_line() {
                editor.move_up();
            }
        }
        Action::CursorDown => {
            if editor.is_single_line() {
                editor.history_next();
            } else if !editor.at_last_line() {
                editor.move_down();
            }
        }
        Action::CursorWordLeft => editor.move_word_left(),
        Action::CursorWordRight => editor.move_word_right(),
        Action::CursorHome => editor.move_home(),
        Action::CursorEnd => editor.move_end(),
        Action::CursorBufferStart => editor.move_buffer_start(),
        Action::CursorBufferEnd => editor.move_buffer_end(),
        Action::DeleteWordForward => editor.delete_word_forward(),
        Action::Undo => editor.undo(),
        Action::Redo => editor.redo(),
        Action::PageUp => session.transcript.scroll_up(10),
        Action::PageDown => session.transcript.scroll_down(10),
        _ => {}
    }
}

pub fn submit_composer(state: &mut AppState) -> Vec<Effect> {
    let Some(session) = state.active_session_mut() else {
        return Vec::new();
    };
    session.menu = None;
    let raw = session.composer.text();
    if raw.trim().is_empty() {
        return Vec::new();
    }
    if let Some(invocation) = commands::parse(&raw) {
        let typed = raw.trim().to_owned();
        let mut args = invocation.args.clone();
        if commands::find(&invocation.name).is_none() {
            let expanded_raw = session.composer.expanded_text();
            if let Some(expanded) = commands::parse(&expanded_raw)
                && expanded.name == invocation.name
            {
                args = expanded.args;
            }
        }
        session.composer.clear();
        return execute_command_with_typed(state, &invocation.name, &args, Some(&typed));
    }
    if session.read_only {
        session.composer.clear();
        state.set_toast(t!("app.read_only_send"), ToastKind::Warning);
        return Vec::new();
    }
    let text = session.composer.submit();
    let session_id = state.active_id.clone();
    queue_user_prompt_for_session(state, &session_id, text.clone(), &text)
}

pub(crate) fn queue_user_prompt_for_session(
    state: &mut AppState,
    session: &str,
    text: String,
    title_text: &str,
) -> Vec<Effect> {
    let Some(session_state) = state.sessions.get_mut(session) else {
        return Vec::new();
    };
    let is_first_prompt = !session_state.transcript.has_user_message();
    session_state.queued += usize::from(session_state.running_turn);
    session_state.transcript.push_user(text.clone());
    if is_first_prompt {
        session_state.title = make_session_title(title_text);
    }
    vec![Effect::Submit {
        session: session.to_owned(),
        text,
    }]
}

pub(crate) fn make_session_title(text: &str) -> String {
    let display = crate::skills::display_text(text);
    let first_line = display.lines().next().unwrap_or("").trim();
    if first_line.chars().count() <= 32 {
        first_line.to_owned()
    } else {
        let prefix: String = first_line.chars().take(31).collect();
        format!("{prefix}…")
    }
}
