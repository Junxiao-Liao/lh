use super::{handle_inline_editor_key, login_ext};
use crate::{
    app::{
        effect::Effect,
        state::{AppState, Overlay},
    },
    config::{ConfigEdit, ConfigOutcome, ConfigSurface},
    keymap::Action,
    login::{LoginContinuation, LoginFlow},
    models::{
        ModelEffortCommit, ModelEffortKeyOutcome, ModelEffortPicker, ModelEffortStage,
        PickerContinuation, format_effort, handle_model_effort_key,
    },
    terminal::Key,
};

pub(super) use login_ext::{cancel_login_continuation, handle_extension_setup, handle_login};

pub(super) fn handle_config(
    state: &mut AppState,
    mut surface: ConfigSurface,
    key: Key,
    action: Option<Action>,
) -> Vec<Effect> {
    if matches!(surface.edit, Some(ConfigEdit::ModelEffort(_))) {
        return handle_config_model_effort(state, surface, key, action);
    }
    if matches!(surface.edit, Some(ConfigEdit::ExtensionDrawer(_))) {
        return handle_config_extension_drawer(state, surface, key, action);
    }
    if surface.edit.is_some() {
        return handle_config_text_edit(state, surface, key, action);
    }
    if surface.inline_choice.is_some() {
        return handle_config_inline_choice(state, surface, key);
    }

    let split_layout = state.width >= 100;
    surface.normalize_layout(split_layout);
    match key {
        Key::Left => {
            let outcome = surface.step_left();
            return finish_config(state, surface, outcome);
        }
        Key::Right => {
            let outcome = surface.step_right();
            return finish_config(state, surface, outcome);
        }
        Key::Tab => surface.cycle_page(true, split_layout),
        Key::BackTab => surface.cycle_page(false, split_layout),
        Key::Esc => {
            let outcome = surface.cancel_with_split(split_layout);
            return finish_config(state, surface, outcome);
        }
        Key::Ctrl('s') => surface.toggle_scope(),
        Key::Ctrl('r') => {
            let outcome = surface.reset_selected();
            return finish_config(state, surface, outcome);
        }
        Key::Char(' ') => {
            let outcome = surface.toggle_selected_space();
            if !matches!(outcome, ConfigOutcome::None) {
                return finish_config(state, surface, outcome);
            }
        }
        Key::Up => surface.move_up(),
        Key::Down => surface.move_down(),
        Key::PageUp => surface.move_page_up(),
        Key::PageDown => surface.move_page_down(),
        Key::Home => surface.move_home(),
        Key::End => surface.move_end(),
        Key::Enter => {
            let outcome = surface.activate_selected();
            return finish_config(state, surface, outcome);
        }
        _ => {}
    }
    state.push_overlay(Overlay::Config(Box::new(surface)));
    Vec::new()
}

fn handle_config_model_effort(
    state: &mut AppState,
    mut surface: ConfigSurface,
    key: Key,
    action: Option<Action>,
) -> Vec<Effect> {
    if let Some(ConfigEdit::ModelEffort(picker)) = &mut surface.edit {
        match handle_model_effort_key(picker, key, action) {
            ModelEffortKeyOutcome::Close => {
                let outcome = surface.cancel();
                return finish_config(state, surface, outcome);
            }
            ModelEffortKeyOutcome::Commit(commit) => {
                let outcome = match commit {
                    ModelEffortCommit::Inherit { slot } => ConfigOutcome::ResetSlot {
                        slot,
                        scope: picker.scope,
                    },
                    ModelEffortCommit::Set {
                        slot,
                        model,
                        effort,
                        ..
                    } => ConfigOutcome::WriteMany {
                        entries: vec![
                            (slot.model_key().to_owned(), model),
                            (slot.effort_key().to_owned(), format_effort(effort)),
                        ],
                        scope: picker.scope,
                    },
                };
                surface.edit = None;
                return finish_config(state, surface, outcome);
            }
            ModelEffortKeyOutcome::SkipAutoMode => {}
            ModelEffortKeyOutcome::Consumed => {
                surface.target_scope = picker.scope;
                if matches!(
                    key,
                    Key::Char(_)
                        | Key::Backspace
                        | Key::Delete
                        | Key::CtrlBackspace
                        | Key::AltBackspace
                        | Key::CtrlDelete
                        | Key::AltDelete
                        | Key::Ctrl('w')
                        | Key::Ctrl('h')
                        | Key::Alt('d')
                        | Key::Alt('D')
                ) {
                    surface.model_list_scroll = None;
                    surface.editor_scroll = None;
                }
            }
        }
    }
    state.push_overlay(Overlay::Config(Box::new(surface)));
    Vec::new()
}

fn handle_config_extension_drawer(
    state: &mut AppState,
    mut surface: ConfigSurface,
    key: Key,
    action: Option<Action>,
) -> Vec<Effect> {
    let is_editing_text = matches!(
        &surface.edit,
        Some(ConfigEdit::ExtensionDrawer(drawer)) if drawer.is_editing_text()
    );
    surface.message = None;
    if matches!(key, Key::Esc) {
        let outcome = surface.cancel();
        return finish_config(state, surface, outcome);
    }
    if matches!(key, Key::Ctrl('s')) {
        surface.toggle_scope();
        state.push_overlay(Overlay::Config(Box::new(surface)));
        return Vec::new();
    }
    if matches!(key, Key::Enter) {
        let outcome = surface.confirm_edit();
        return finish_config(state, surface, outcome);
    }
    if is_editing_text {
        if let Some(editor) = surface.active_editor_mut()
            && handle_inline_editor_key(editor, key, action)
        {
            surface.editor_scroll = None;
            state.push_overlay(Overlay::Config(Box::new(surface)));
            return Vec::new();
        }
        match key {
            Key::Backspace => surface.edit_backspace(),
            Key::Char(character) => surface.edit_input(&character.to_string()),
            _ => {}
        }
        state.push_overlay(Overlay::Config(Box::new(surface)));
        return Vec::new();
    }
    match key {
        Key::Up => surface.move_up(),
        Key::Down => surface.move_down(),
        Key::Home => surface.move_home(),
        Key::End => surface.move_end(),
        Key::Left => {
            surface.step_left();
        }
        Key::Right => {
            surface.step_right();
        }
        Key::Char(' ') => {
            if let Some(ConfigEdit::ExtensionDrawer(drawer)) = &mut surface.edit {
                drawer.toggle_space();
            }
        }
        Key::Ctrl('r') => {
            if let Some(ConfigEdit::ExtensionDrawer(drawer)) = &mut surface.edit {
                surface.message = drawer.remove_or_restore_focused_server();
                surface.message_is_error = false;
            }
        }
        _ => {}
    }
    state.push_overlay(Overlay::Config(Box::new(surface)));
    Vec::new()
}

fn handle_config_text_edit(
    state: &mut AppState,
    mut surface: ConfigSurface,
    key: Key,
    action: Option<Action>,
) -> Vec<Effect> {
    surface.message = None;
    surface.message_is_error = false;
    if matches!(key, Key::Esc) {
        surface.cancel();
        state.push_overlay(Overlay::Config(Box::new(surface)));
        return Vec::new();
    }
    if matches!(key, Key::Ctrl('s')) {
        surface.toggle_scope();
        state.push_overlay(Overlay::Config(Box::new(surface)));
        return Vec::new();
    }
    if matches!(key, Key::Enter) {
        let outcome = surface.confirm_edit();
        return finish_config(state, surface, outcome);
    }
    if let Some(editor) = surface.active_editor_mut()
        && handle_inline_editor_key(editor, key, action)
    {
        surface.sync_filter();
        state.push_overlay(Overlay::Config(Box::new(surface)));
        return Vec::new();
    }
    match key {
        Key::Up => surface.move_up(),
        Key::Down => surface.move_down(),
        Key::PageUp => surface.move_page_up(),
        Key::PageDown => surface.move_page_down(),
        Key::Backspace => surface.edit_backspace(),
        Key::Char(character) => surface.edit_input(&character.to_string()),
        _ => {}
    }
    state.push_overlay(Overlay::Config(Box::new(surface)));
    Vec::new()
}

fn handle_config_inline_choice(
    state: &mut AppState,
    mut surface: ConfigSurface,
    key: Key,
) -> Vec<Effect> {
    match key {
        Key::Up => surface.move_inline_choice(false),
        Key::Down => surface.move_inline_choice(true),
        Key::Enter => {
            let outcome = surface.confirm_inline_choice();
            return finish_config(state, surface, outcome);
        }
        Key::Esc | Key::Char(' ') => surface.close_inline_choice(),
        _ => {}
    }
    state.push_overlay(Overlay::Config(Box::new(surface)));
    Vec::new()
}

fn finish_config(
    state: &mut AppState,
    mut surface: ConfigSurface,
    outcome: ConfigOutcome,
) -> Vec<Effect> {
    match outcome {
        ConfigOutcome::Write { key, value, scope } => {
            state.push_overlay(Overlay::Config(Box::new(surface)));
            vec![Effect::WriteConfig { key, value, scope }]
        }
        ConfigOutcome::WriteMany { entries, scope } => {
            let primary_model = entries
                .iter()
                .find(|(k, _)| k == "model")
                .map(|(_, v)| v.clone());
            state.push_overlay(Overlay::Config(Box::new(surface)));
            let mut effects = vec![Effect::WriteConfigMany { entries, scope }];
            if let Some(reference) = primary_model {
                let session = state.active_id.clone();
                effects.push(Effect::SetModel {
                    session,
                    reference,
                    scope,
                });
            }
            effects
        }
        ConfigOutcome::Reset { key, scope } => {
            state.push_overlay(Overlay::Config(Box::new(surface)));
            vec![Effect::ResetConfig { key, scope }]
        }
        ConfigOutcome::ResetSlot { slot, scope } => {
            state.push_overlay(Overlay::Config(Box::new(surface)));
            vec![Effect::ResetConfigMany {
                keys: vec![slot.model_key().to_owned(), slot.effort_key().to_owned()],
                scope,
            }]
        }
        ConfigOutcome::SetModelProtocol {
            model_ref,
            protocol,
            scope,
        } => {
            state.push_overlay(Overlay::Config(Box::new(surface)));
            vec![Effect::SetModelProtocol {
                model_ref,
                protocol,
                scope,
            }]
        }
        ConfigOutcome::ClearModelProtocol { model_ref, scope } => {
            state.push_overlay(Overlay::Config(Box::new(surface)));
            vec![Effect::ClearModelProtocol { model_ref, scope }]
        }
        ConfigOutcome::Revoke(entry) => {
            state.push_overlay(Overlay::Config(Box::new(surface)));
            vec![Effect::RevokeGrant(entry)]
        }
        ConfigOutcome::OpenModelSlot { slot, scope } => {
            open_config_model_slot(state, surface, slot, scope)
        }
        ConfigOutcome::OpenExtensionSetup => {
            let continuation = crate::extension_setup::ExtensionSetupContinuation::ReturnToConfig {
                route: surface.route.clone(),
                scope: surface.target_scope,
                onboarding_entry_page: surface.onboarding_entry_page,
            };
            state.push_overlay(Overlay::ExtensionSetup(Box::new(
                crate::extension_setup::ExtensionSetupFlow::new(continuation),
            )));
            Vec::new()
        }
        ConfigOutcome::ApplyExtensionConfig(apply) => {
            state.push_overlay(Overlay::Config(Box::new(surface)));
            vec![Effect::ApplyExtensionConfig(apply)]
        }
        ConfigOutcome::OpenLogin => {
            state.push_overlay(Overlay::Login(LoginFlow::with_continuation(
                state.providers.clone(),
                false,
                LoginContinuation::ReturnToConfig {
                    route: surface.route,
                    scope: surface.target_scope,
                    onboarding_entry_page: surface.onboarding_entry_page,
                },
            )));
            Vec::new()
        }
        ConfigOutcome::Close => Vec::new(),
        ConfigOutcome::None => {
            if surface.edit.is_none() {
                surface.message = None;
            }
            state.push_overlay(Overlay::Config(Box::new(surface)));
            Vec::new()
        }
    }
}

fn open_config_model_slot(
    state: &mut AppState,
    mut surface: ConfigSurface,
    slot: crate::models::ModelSlot,
    scope: lh_core::api::config::WriteScope,
) -> Vec<Effect> {
    let resolved = crate::models::resolve_slot(slot, &surface.snapshot.keys);
    let inherited_summary = slot.parent().map(|parent| {
        let p = crate::models::resolve_slot(parent, &surface.snapshot.keys);
        match p.model {
            Some(m) => format!(
                "{} · {}",
                crate::models::short_model_name(&m),
                crate::models::effort_label(p.effort)
            ),
            None => rust_i18n::t!(crate::models::strings::UNSET).to_string(),
        }
    });
    let provider_names: Vec<String> = state.providers.iter().map(|p| p.id.clone()).collect();
    let picker = ModelEffortPicker::loading(crate::models::ModelPickerInit {
        slot,
        active_model: resolved.model,
        inherited_summary,
        initial_effort: resolved.effort,
        providers: provider_names,
        scope,
        stage: ModelEffortStage::ChooseModel,
        continuation: PickerContinuation::Close,
    });
    surface.open_model_effort(picker);
    state.push_overlay(Overlay::Config(Box::new(surface)));
    vec![Effect::LoadConfigModelSlot { slot, scope }]
}
