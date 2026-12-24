use lh_core::api::config::WriteScope;

use super::{handle_overlay, prompt::finish_question};
use crate::{
    app::{
        effect::Effect,
        state::{AppState, Overlay},
    },
    config::ConfigEdit,
    terminal::Key,
    ui::{HitTarget, is_approval_in_grace},
};

pub(super) fn handle_prompt_click(
    state: &mut AppState,
    target: &HitTarget,
    mut activate: bool,
) -> Vec<Effect> {
    match *target {
        HitTarget::ApprovalChoice(index) => {
            let now = crate::engine::now_ms().0.max(0) as u64;
            if let Some(Overlay::Approval {
                view, opened_at_ms, ..
            }) = state.active_overlay_mut()
            {
                view.selection.select_position(index);
                activate = !is_approval_in_grace(*opened_at_ms, now);
            }
        }
        HitTarget::QuestionTab(index) => {
            if let Some(Overlay::Question { view, .. }) = state.active_overlay_mut() {
                view.go_to_tab(index);
            }
            activate = false;
        }
        HitTarget::QuestionOption(index) => {
            let now = crate::engine::now_ms().0.max(0) as u64;
            if let Some(Overlay::Question {
                mut view,
                answer,
                opened_at_ms,
            }) = state.pop_overlay()
            {
                match crate::question::handle_question_click(&mut view, index, opened_at_ms, now) {
                    crate::question::QuestionInputOutcome::Answer(reply) => {
                        let _ = answer.send(reply);
                        finish_question(state);
                    }
                    crate::question::QuestionInputOutcome::Pending => {
                        state.push_overlay(Overlay::Question {
                            view,
                            answer,
                            opened_at_ms,
                        });
                    }
                }
            }
            return Vec::new();
        }
        HitTarget::QuestionNote => {
            if let Some(Overlay::Question { view, .. }) = state.active_overlay_mut() {
                view.open_note();
            }
            return Vec::new();
        }
        HitTarget::TrustChoice(index) => {
            if let Some(Overlay::Trust { selection, .. }) = state.active_overlay_mut() {
                selection.select_position(index);
            }
            activate = true;
        }
        _ => {}
    }
    if activate {
        handle_overlay(state, Key::Enter)
    } else {
        Vec::new()
    }
}

pub(super) fn handle_config_click(
    state: &mut AppState,
    target: &HitTarget,
    mut activate: bool,
) -> Vec<Effect> {
    match *target {
        HitTarget::ConfigRailPage(index) => {
            let split = state.width >= 100;
            if let Some(Overlay::Config(surface)) = state.active_overlay_mut()
                && surface.edit.is_none()
            {
                surface.select_rail_page(index, split);
            }
            return Vec::new();
        }
        HitTarget::ConfigChoiceRow(index) => {
            let mut confirm_inline = false;
            if let Some(Overlay::Config(surface)) = state.active_overlay_mut() {
                if surface.inline_choice.is_some() {
                    if let Some(choice) = &mut surface.inline_choice {
                        choice.position = index.min(choice.options.len().saturating_sub(1));
                    }
                    confirm_inline = true;
                } else if let Some(ConfigEdit::ModelProtocolChoice { selection, .. }) =
                    &mut surface.edit
                {
                    selection.select_position(index);
                    activate = true;
                }
            }
            if confirm_inline {
                return handle_overlay(state, Key::Enter);
            }
        }
        HitTarget::ConfigBodyRow(index) => {
            let mut toggle = false;
            let mut in_drawer = false;
            if let Some(Overlay::Config(surface)) = state.active_overlay_mut() {
                if let Some(ConfigEdit::ExtensionDrawer(drawer)) = &mut surface.edit {
                    if !drawer.is_editing_text() {
                        let was_selected = drawer.focused_field == index;
                        drawer.focused_field = index.min(drawer.fields.len().saturating_sub(1));
                        activate |= was_selected;
                    }
                    in_drawer = true;
                } else {
                    let was_selected = surface.route != crate::config::ConfigRoute::Hub
                        && surface.selection.selected_position() == index;
                    if !was_selected {
                        surface.close_inline_choice();
                    }
                    if surface.route == crate::config::ConfigRoute::Hub {
                        surface.focus_body();
                    } else {
                        surface.pane = crate::config::ConfigPane::Body;
                    }
                    surface.selection.select_position(index);
                    toggle = surface.selected_item().is_some_and(|item| {
                        let action = item.space_action.as_ref().unwrap_or(&item.action);
                        matches!(
                            action,
                            crate::config::ConfigItemAction::ToggleBool { .. }
                                | crate::config::ConfigItemAction::ToggleToolInList { .. }
                        )
                    });
                    activate |= was_selected && !toggle;
                }
            }
            if !in_drawer && toggle {
                return handle_overlay(state, Key::Char(' '));
            }
        }
        HitTarget::ConfigScope(index) => {
            if let Some(Overlay::Config(surface)) = state.active_overlay_mut() {
                surface.target_scope = if index == 0 {
                    WriteScope::Project
                } else {
                    WriteScope::Global
                };
                if let Some(ConfigEdit::ModelEffort(picker)) = &mut surface.edit {
                    picker.scope = surface.target_scope;
                }
            }
            return Vec::new();
        }
        _ => {}
    }
    if activate {
        handle_overlay(state, Key::Enter)
    } else {
        Vec::new()
    }
}

pub(super) fn handle_form_click(state: &mut AppState, target: &HitTarget) -> Vec<Effect> {
    match *target {
        HitTarget::FormField(field) => match state.active_overlay_mut() {
            Some(Overlay::Login(flow)) => {
                if let crate::login::LoginStage::CustomProvider(form) = &mut flow.stage {
                    form.dialog.focus_field(field);
                }
            }
            Some(Overlay::ExtensionSetup(flow)) => {
                if let Some(dialog) = flow.active_form_dialog() {
                    dialog.focus_field(field);
                }
            }
            _ => {}
        },
        HitTarget::FormChoiceOption { field, option } => match state.active_overlay_mut() {
            Some(Overlay::Login(flow)) => {
                if let crate::login::LoginStage::CustomProvider(form) = &mut flow.stage {
                    form.dialog.choose_option(field, option);
                }
            }
            Some(Overlay::ExtensionSetup(flow)) => {
                if let Some(dialog) = flow.active_form_dialog() {
                    dialog.choose_option(field, option);
                }
            }
            _ => {}
        },
        HitTarget::FormToggleOption { field, option } => match state.active_overlay_mut() {
            Some(Overlay::Login(flow)) => {
                if let crate::login::LoginStage::CustomProvider(form) = &mut flow.stage {
                    form.dialog.toggle_option(field, option);
                }
            }
            Some(Overlay::ExtensionSetup(flow)) => {
                if let Some(dialog) = flow.active_form_dialog() {
                    dialog.toggle_option(field, option);
                }
            }
            _ => {}
        },
        HitTarget::FormSubmit => {
            let mut focused = false;
            match state.active_overlay_mut() {
                Some(Overlay::Login(flow)) => {
                    if let crate::login::LoginStage::CustomProvider(form) = &mut flow.stage {
                        form.dialog.focus_submit();
                        focused = true;
                    }
                }
                Some(Overlay::ExtensionSetup(flow)) => {
                    if let Some(dialog) = flow.active_form_dialog() {
                        dialog.focus_submit();
                        focused = true;
                    }
                }
                _ => {}
            }
            if focused {
                return handle_overlay(state, Key::Enter);
            }
        }
        HitTarget::FormCancel => {
            if matches!(
                state.active_overlay(),
                Some(Overlay::Login(_) | Overlay::ExtensionSetup(_))
            ) {
                return handle_overlay(state, Key::Esc);
            }
        }
        _ => {}
    }
    Vec::new()
}
