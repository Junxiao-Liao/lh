use super::{
    composer_input::{accept_menu_item, handle_composer, sync_inline_menu},
    effect::Effect,
    overlay_input,
    session_event::footer_count,
    slash_command::{cycle_mode, execute_command},
    state::{AppState, Overlay, ToastKind},
};
use crate::ui::{HitTarget, ScrollZone};

pub(super) fn toggle_copy_mode(state: &mut AppState) -> Vec<Effect> {
    if !state.alt_screen {
        return Vec::new();
    }
    state.copy_mode = !state.copy_mode;
    if state.copy_mode {
        state.drag_selection = None;
        state.screen_selection = None;
        state.set_toast(
            "Copy Mode on (native terminal selection enabled; press Ctrl+S to exit)",
            ToastKind::Info,
        );
        return vec![Effect::SetMouseCapture(false)];
    }
    state.set_toast("Copy Mode off", ToastKind::Info);
    vec![Effect::SetMouseCapture(true)]
}

pub(super) fn handle_mouse_click(
    state: &mut AppState,
    target: HitTarget,
    is_double: bool,
) -> Vec<Effect> {
    match target {
        HitTarget::HeaderCopyMode => toggle_copy_mode(state),
        HitTarget::Tab(index) => {
            state.tabs.set_active(index);
            state.drag_selection = None;
            state.screen_selection = None;
            Vec::new()
        }
        HitTarget::TabClose(index) => {
            if state.tabs.len() > 1
                && let Some(entry) = state.tabs.entries().get(index)
            {
                return vec![Effect::CloseSession {
                    id: entry.id.clone(),
                }];
            }
            Vec::new()
        }
        HitTarget::Composer => Vec::new(),
        HitTarget::StatusMode => cycle_mode(state),
        HitTarget::StatusModel => execute_command(state, "model", ""),
        HitTarget::StatusContext => execute_command(state, "context", ""),
        HitTarget::StatusBrief => {
            state.brief_mode = !state.brief_mode;
            Vec::new()
        }
        HitTarget::StatusScrollBottom => {
            if let Some(session) = state.active_session_mut() {
                session.transcript.scroll_to_bottom();
            }
            Vec::new()
        }
        HitTarget::WelcomeCommand(command) => {
            if command == "?" {
                state.push_overlay(Overlay::Help { scroll: 0 });
                return Vec::new();
            }
            if command == "@file" {
                if let Some(session) = state.active_session_mut() {
                    session.composer.insert_char('@');
                }
                return sync_inline_menu(state);
            }
            if let Some(name) = command.strip_prefix('/') {
                return execute_command(state, name, "");
            }
            Vec::new()
        }
        HitTarget::TaskFooterRow(index) => {
            let session_id = state.tabs.active_id().unwrap_or("").to_owned();
            let count = state.active_session().map(footer_count).unwrap_or(0);
            state.footer.enter(count);
            state.footer.selection = index.min(count.saturating_sub(1));
            let effect = state.active_session().and_then(|session_state| {
                match session_state.tasks.get(index) {
                    Some(task) => Some(Effect::LoadTaskOutput {
                        session: session_id.clone(),
                        task_id: task.task_id.clone(),
                    }),
                    None => session_state
                        .children
                        .get(index.saturating_sub(session_state.tasks.len()))
                        .map(|child| Effect::OpenChildSession {
                            id: child.child_id.as_str().to_owned(),
                        }),
                }
            });
            effect.into_iter().collect()
        }
        HitTarget::TasksFooterFocus => {
            let count = state.active_session().map(footer_count).unwrap_or(0);
            if count > 0 {
                state.footer.enter(count);
            }
            Vec::new()
        }
        HitTarget::MainKey(key) => handle_composer(state, key),
        HitTarget::CompletionItem(index) => {
            if let Some(menu) = state
                .active_session_mut()
                .and_then(|session| session.menu.as_mut())
            {
                menu.select_position(index);
            }
            accept_menu_item(state, true)
        }
        HitTarget::TranscriptToggleBlock(index) => {
            if let Some(session) = state.active_session_mut() {
                session.transcript.toggle_block_fold(index);
            }
            Vec::new()
        }
        HitTarget::ToastDismiss => {
            state.toast = None;
            Vec::new()
        }
        other => overlay_input::handle_overlay_click(state, other, is_double),
    }
}

pub(super) fn handle_mouse_scroll(
    state: &mut AppState,
    zone: Option<ScrollZone>,
    up: bool,
) -> Vec<Effect> {
    match zone {
        Some(ScrollZone::CompletionMenu) => {
            if let Some(menu) = state
                .active_session_mut()
                .and_then(|session| session.menu.as_mut())
            {
                if up {
                    menu.move_up();
                } else {
                    menu.move_down();
                }
            }
        }
        Some(ScrollZone::TasksFooter) => {
            let len = state.active_session().map(footer_count).unwrap_or(0);
            if len > 0 {
                let current = state.footer.scroll_offset.unwrap_or(0);
                state.footer.scroll_offset = Some(if up {
                    current.saturating_sub(3)
                } else {
                    current.saturating_add(3).min(len.saturating_sub(1))
                });
            }
        }
        Some(ScrollZone::Transcript) => {
            if let Some(session) = state.active_session_mut() {
                if up {
                    session.transcript.scroll_up(3);
                } else {
                    session.transcript.scroll_down(3);
                }
            }
        }
        _ => {}
    }
    Vec::new()
}

pub(super) fn handle_scrollbar_set(
    state: &mut AppState,
    zone: ScrollZone,
    offset: usize,
    max_offset: usize,
) -> Vec<Effect> {
    match zone {
        ScrollZone::Transcript => {
            if let Some(session) = state.active_session_mut() {
                session
                    .transcript
                    .set_scroll_offset(max_offset.saturating_sub(offset));
            }
        }
        ScrollZone::OverlayPrimary => overlay_input::set_overlay_primary_scroll(state, offset),
        ScrollZone::OverlayList => overlay_input::set_overlay_list_scroll(state, offset),
        ScrollZone::ConfigBody => {
            if let Some(Overlay::Config(surface)) = state.active_overlay_mut() {
                if surface.edit.is_some() {
                    surface.set_editor_scroll(offset);
                } else {
                    surface.set_body_scroll(offset);
                }
            }
        }
        ScrollZone::ConfigRail => {
            if let Some(Overlay::Config(surface)) = state.active_overlay_mut() {
                surface.set_rail_scroll(offset);
            }
        }
        ScrollZone::ConfigModelList => {
            if let Some(Overlay::Config(surface)) = state.active_overlay_mut() {
                surface.set_model_list_scroll(offset);
            }
        }
        ScrollZone::CompletionMenu => {
            if let Some(menu) = state
                .active_session_mut()
                .and_then(|session| session.menu.as_mut())
            {
                menu.scroll_offset = Some(offset.min(max_offset));
            }
        }
        ScrollZone::TasksFooter => {
            state.footer.scroll_offset = Some(offset.min(max_offset));
        }
    }
    Vec::new()
}
