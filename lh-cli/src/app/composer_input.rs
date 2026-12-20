use rust_i18n::t;

use super::{
    effect::Effect,
    overlay_input,
    pointer_dispatch::toggle_copy_mode,
    session_event::footer_count,
    slash_command::{cycle_mode, execute_command, execute_command_with_typed},
    state::{AppState, Overlay, SessionState, ToastKind},
};
use crate::{
    commands,
    composer::{Menu, MenuKind, detect_trigger},
    keymap::Action,
    modes::{StudyPhase, strings as mode_strings},
    terminal::{Input, Key, MouseAction},
    transcript::Block,
};

const DOUBLE_ESC_WINDOW_MS: u64 = 500;
const DOUBLE_CTRL_C_WINDOW_MS: u64 = 2000;

pub(super) fn handle_input(state: &mut AppState, input: Input) -> Vec<Effect> {
    match input {
        Input::Resize(width, height) => {
            state.width = width;
            state.height = height;
            Vec::new()
        }
        Input::Focus(focused) => {
            state.terminal_focused = focused;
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

pub(super) fn handle_composer(state: &mut AppState, key: Key) -> Vec<Effect> {
    let action = state.keymap.resolve(key);

    if state.footer.focused {
        state.last_empty_esc_ms = None;
        let count = state.active_session().map(footer_count).unwrap_or(0);
        match key {
            Key::Esc => {
                state.footer.exit();
                return Vec::new();
            }
            Key::Up => {
                state.footer.move_up();
                return Vec::new();
            }
            Key::Down => {
                state.footer.move_down(count);
                return Vec::new();
            }
            Key::Enter => {
                let session = state.tabs.active_id().unwrap_or("").to_owned();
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
                return target.into_iter().collect();
            }
            _ => state.footer.exit(),
        }
    }

    if let Some(Action::ToggleCopyMode) = action {
        return toggle_copy_mode(state);
    }

    if let Some(Action::ToggleBrief) = action {
        state.brief_mode = !state.brief_mode;
        let label = if state.brief_mode {
            "brief mode (thinking & tools collapsed)"
        } else {
            "full mode (thinking & tools expanded)"
        };
        state.set_toast(label, ToastKind::Info);
        return Vec::new();
    }

    if let Some(Action::Redraw) = action {
        return vec![Effect::Redraw];
    }

    if let Some(Action::BackgroundTask) = action {
        let session = state.tabs.active_id().unwrap_or("").to_owned();
        return vec![Effect::BackgroundCommand { session }];
    }

    if let Some(Action::Quit) = action
        && state
            .active_session()
            .is_some_and(|session| session.composer.is_empty())
    {
        return vec![Effect::Quit];
    }

    if let Some(Action::Interrupt) = action {
        return handle_ctrl_c(state);
    }

    if let Some(Action::CycleMode) = action {
        return cycle_mode(state);
    }

    if let Some(Action::ToggleHelp) = action {
        state.push_overlay(Overlay::Help { scroll: 0 });
        return Vec::new();
    }

    if let Some(Action::ReviewDiff) = action {
        let diff = state.active_session().and_then(|session| {
            session
                .transcript
                .blocks()
                .iter()
                .rev()
                .find_map(|block| match block {
                    Block::Tool {
                        output: Some(output),
                        ..
                    } if crate::diff::is_unified_diff(output) => Some(crate::diff::parse(output)),
                    _ => None,
                })
        });
        match diff {
            Some(diff) => state.push_overlay(Overlay::Diff { diff, scroll: 0 }),
            None => state.set_toast(t!("app.no_diff"), ToastKind::Info),
        }
        return Vec::new();
    }

    if let Some(Action::NextTab) = action {
        state.tabs.next();
        state.drag_selection = None;
        return Vec::new();
    }
    if let Some(Action::PreviousTab) = action {
        state.tabs.previous();
        state.drag_selection = None;
        return Vec::new();
    }
    if let Some(Action::CloseTab) = action {
        let id = state.tabs.active_id().unwrap_or("").to_owned();
        return vec![Effect::CloseSession { id }];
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
        && let Some(effects) = handle_active_menu_key(state, key, action)
    {
        return effects;
    }

    if matches!(action, Some(Action::Submit)) {
        return submit_composer(state);
    }

    if matches!(action, Some(Action::Cancel)) {
        return handle_escape(state);
    }

    if matches!(key, Key::Char('?'))
        && state
            .active_session()
            .is_some_and(|session| session.composer.is_empty() && session.menu.is_none())
    {
        state.push_overlay(Overlay::Help { scroll: 0 });
        return Vec::new();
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
        let session = state.tabs.active_id().unwrap_or("").to_owned();
        if let StudyPhase::Learning { session: studying } = &state.study
            && studying == &session
        {
            state.study = StudyPhase::Idle;
            state.set_toast(t!(mode_strings::STUDY_CANCELED), ToastKind::Warning);
        } else {
            state.set_toast(t!("app.interrupting_ctrl_c"), ToastKind::Info);
        }
        return vec![Effect::Interrupt { session }];
    }
    let has_draft = state
        .active_session()
        .is_some_and(|session| !session.composer.is_empty());
    if has_draft {
        if let Some(session) = state.active_session_mut() {
            session.composer.clear_undoable();
        }
        state.set_toast("draft cleared (ctrl+z to undo)", ToastKind::Info);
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
    state.set_toast("press Ctrl+C again to quit", ToastKind::Info);
    Vec::new()
}

fn handle_escape(state: &mut AppState) -> Vec<Effect> {
    if state.drag_selection.take().is_some() || state.screen_selection.take().is_some() {
        return Vec::new();
    }
    let running = state.active_session().is_some_and(|session| {
        session.running_turn || session.turn_started_ms.is_some() || session.active_slash_runs > 0
    });
    if running {
        let session = state.tabs.active_id().unwrap_or("").to_owned();
        if let StudyPhase::Learning { session: studying } = &state.study
            && studying == &session
        {
            state.study = StudyPhase::Idle;
            state.set_toast(t!(mode_strings::STUDY_CANCELED), ToastKind::Warning);
        } else {
            state.set_toast(t!("app.interrupting"), ToastKind::Info);
        }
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

fn handle_active_menu_key(
    state: &mut AppState,
    key: Key,
    action: Option<Action>,
) -> Option<Vec<Effect>> {
    let menu_has_items = state
        .active_session()
        .and_then(|s| s.menu.as_ref())
        .is_some_and(|menu| !menu.selection.is_empty());
    match (key, action) {
        (Key::Esc, _) | (_, Some(Action::Cancel)) => {
            if let Some(session) = state.active_session_mut() {
                session.menu = None;
            }
            Some(Vec::new())
        }
        (Key::Up, _) if menu_has_items => {
            if let Some(menu) = state.active_session_mut().and_then(|s| s.menu.as_mut()) {
                menu.move_up();
            }
            Some(Vec::new())
        }
        (Key::Down, _) if menu_has_items => {
            if let Some(menu) = state.active_session_mut().and_then(|s| s.menu.as_mut()) {
                menu.move_down();
            }
            Some(Vec::new())
        }
        (Key::Tab, _) | (_, Some(Action::Complete)) if menu_has_items => {
            Some(accept_menu_item(state, false))
        }
        (Key::Enter, _) | (_, Some(Action::Submit)) if menu_has_items => {
            Some(accept_menu_item(state, true))
        }
        _ => None,
    }
}

pub(super) fn accept_menu_item(state: &mut AppState, execute_if_command: bool) -> Vec<Effect> {
    let Some(session) = state.active_session_mut() else {
        return Vec::new();
    };
    let Some(menu) = session.menu.take() else {
        return Vec::new();
    };
    let Some(selected) = menu.selection.selected_item().map(str::to_owned) else {
        return Vec::new();
    };
    match menu.kind {
        MenuKind::Commands => {
            let cmd_name = selected
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_start_matches('/')
                .to_owned();
            let wants_args =
                commands::find(&cmd_name).is_some_and(|cmd| cmd.args == commands::ArgShape::Text);
            if execute_if_command && !wants_args {
                session.composer.clear();
                return execute_command(state, &cmd_name, "");
            }
            session.composer.replace_line_range(
                menu.line_index,
                menu.start_char,
                menu.end_char,
                &format!("/{cmd_name} "),
            );
            Vec::new()
        }
        MenuKind::Files => {
            session.composer.replace_line_range(
                menu.line_index,
                menu.start_char,
                menu.end_char,
                &format!("@{selected} "),
            );
            Vec::new()
        }
    }
}

pub(super) fn sync_inline_menu(state: &mut AppState) -> Vec<Effect> {
    let Some(session_id) = state.tabs.active_id().map(str::to_owned) else {
        return Vec::new();
    };
    let Some(trigger) = state
        .active_session()
        .and_then(|session| detect_trigger(&session.composer))
    else {
        if let Some(session) = state.active_session_mut() {
            session.menu = None;
        }
        return Vec::new();
    };
    match trigger.kind {
        MenuKind::Commands => {
            let has_commands_menu = state.active_session().is_some_and(|session| {
                session
                    .menu
                    .as_ref()
                    .is_some_and(|menu| menu.kind == MenuKind::Commands)
            });
            if has_commands_menu {
                if let Some(menu) = state
                    .active_session_mut()
                    .and_then(|session| session.menu.as_mut())
                {
                    menu.update_trigger(&trigger);
                }
            } else {
                let items = crate::skills::completion_items(&state.skills);
                if let Some(session) = state.active_session_mut() {
                    session.menu = Some(Menu::commands(items, &trigger));
                }
                return vec![Effect::RefreshSkills];
            }
            Vec::new()
        }
        MenuKind::Files => {
            let prefix = trigger.query.clone();
            let same_menu = state.active_session().is_some_and(|session| {
                session.menu.as_ref().is_some_and(|menu| {
                    menu.kind == MenuKind::Files
                        && menu.query == prefix
                        && menu
                            .pending_file_request
                            .is_none_or(|id| id == state.file_completion_request_id)
                })
            });
            if same_menu {
                if let Some(menu) = state
                    .active_session_mut()
                    .and_then(|session| session.menu.as_mut())
                {
                    menu.update_trigger(&trigger);
                }
                return Vec::new();
            }
            state.file_completion_request_id = state.file_completion_request_id.wrapping_add(1);
            let request_id = state.file_completion_request_id;
            if let Some(session) = state.active_session_mut() {
                let mut menu = Menu::files(Vec::new(), &trigger);
                menu.pending_file_request = Some(request_id);
                session.menu = Some(menu);
            }
            vec![Effect::LoadFiles {
                request_id,
                session: session_id,
                prefix,
            }]
        }
    }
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
        Action::DeleteWordForward => editor.delete_word_forward(),
        Action::KillLineBackward => editor.kill_to_start(),
        Action::KillLineForward => editor.kill_to_end(),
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
        Action::HistoryPrevious => editor.history_previous(),
        Action::HistoryNext => editor.history_next(),
        Action::Undo => editor.undo(),
        Action::Redo => editor.redo(),
        Action::ScrollUp => session.transcript.scroll_up(1),
        Action::ScrollDown => session.transcript.scroll_down(1),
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
        state.set_toast(
            "read-only session: cannot send messages",
            ToastKind::Warning,
        );
        return Vec::new();
    }
    let text = session.composer.submit();
    queue_user_prompt(state, text.clone(), &text)
}

fn queue_user_prompt(state: &mut AppState, text: String, title_text: &str) -> Vec<Effect> {
    let Some(session) = state.tabs.active_id().map(str::to_owned) else {
        return Vec::new();
    };
    queue_user_prompt_for_session(state, &session, text, title_text)
}

pub(super) fn queue_user_prompt_for_session(
    state: &mut AppState,
    session: &str,
    text: String,
    title_text: &str,
) -> Vec<Effect> {
    let Some(session_state) = state.sessions.get_mut(session) else {
        return Vec::new();
    };
    let is_first_prompt = !session_state.transcript.has_user_message();
    session_state.queued += 1;
    session_state.transcript.push_user(text.clone());
    if is_first_prompt {
        let title = make_session_title(title_text);
        state.tabs.set_title(session, &title);
    }
    vec![Effect::Submit {
        session: session.to_owned(),
        text,
    }]
}

pub(super) fn make_session_title(text: &str) -> String {
    let display = crate::skills::display_text(text);
    let first_line = display.lines().next().unwrap_or("").trim();
    if first_line.chars().count() <= 32 {
        first_line.to_owned()
    } else {
        let prefix: String = first_line.chars().take(31).collect();
        format!("{prefix}…")
    }
}
