use crate::{
    app::{effect::Effect, slash_command::execute_command, state::AppState},
    commands,
    composer::{Menu, MenuKind, detect_trigger},
    keymap::Action,
    terminal::Key,
};

pub(super) fn handle_active_menu_key(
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

pub(crate) fn accept_menu_item(state: &mut AppState, execute_if_command: bool) -> Vec<Effect> {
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

pub(crate) fn sync_inline_menu(state: &mut AppState) -> Vec<Effect> {
    let session_id = state.active_id.clone();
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
