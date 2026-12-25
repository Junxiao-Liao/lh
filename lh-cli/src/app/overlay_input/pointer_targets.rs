use super::handle_overlay;
use crate::{
    app::{
        effect::Effect,
        state::{AppState, Overlay},
    },
    config::{ConfigEdit, ConfigItemAction, ConfigPane, ConfigRoute, ConfigSurface},
    terminal::Key,
    ui::HitTarget,
};

pub(super) fn handle_config_click(
    state: &mut AppState,
    target: &HitTarget,
    is_double: bool,
) -> Vec<Effect> {
    let Some(Overlay::Config(surface)) = state.active_overlay_mut() else {
        return Vec::new();
    };
    let key = match *target {
        HitTarget::ConfigRailPage(index) if surface.edit.is_none() => {
            surface.select_rail_page(index);
            None
        }
        HitTarget::ConfigChoiceRow(index) => surface.inline_choice.as_mut().map(|choice| {
            choice.position = index.min(choice.options.len().saturating_sub(1));
            Key::Enter
        }),
        HitTarget::ConfigBodyRow(index) => click_config_row(surface, index, is_double),
        _ => None,
    };
    key.map_or_default(|key| handle_overlay(state, key))
}

fn click_config_row(surface: &mut ConfigSurface, index: usize, is_double: bool) -> Option<Key> {
    if let Some(ConfigEdit::ExtensionDrawer(drawer)) = &mut surface.edit {
        return (drawer.focus_clicked_row(index) || is_double).then_some(Key::Enter);
    }
    if surface.edit.is_some() {
        return None;
    }
    if surface.route == ConfigRoute::Hub {
        surface.select_rail_page(index);
        return None;
    }
    let was_selected =
        surface.pane == ConfigPane::Body && surface.selection.selected_position() == index;
    if !was_selected {
        surface.close_inline_choice();
    }
    surface.pane = ConfigPane::Body;
    surface.selection.select_position(index);
    let toggles = surface.selected_item().is_some_and(|item| {
        matches!(
            item.space_action.as_ref().unwrap_or(&item.action),
            ConfigItemAction::ToggleBool { .. } | ConfigItemAction::ToggleToolInList { .. }
        )
    });
    if toggles {
        Some(Key::Char(' '))
    } else {
        (was_selected || is_double).then_some(Key::Enter)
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
