use super::login_ext;
use crate::{
    app::{
        effect::Effect,
        state::{AppState, Overlay},
    },
    composer::apply_editing_key,
    config::{ConfigEdit, ConfigOutcome, ConfigSurface, has_two_panes},
    extension_setup::{ExtensionSetupContinuation, ExtensionSetupFlow},
    keymap::Action,
    models::{
        ModelEffortCommit, ModelEffortKeyOutcome, ModelEffortPicker, ModelEffortStage,
        PickerContinuation, handle_model_effort_key,
    },
    terminal::Key,
    ui::RowMove,
};

pub(super) use login_ext::{handle_extension_setup, handle_login};

pub(super) fn close_config(surface: ConfigSurface) -> Vec<Effect> {
    surface
        .finish_open_edits()
        .map(Effect::ApplyExtensionConfig)
        .into_iter()
        .collect()
}

pub(super) fn handle_config(
    state: &mut AppState,
    mut surface: ConfigSurface,
    key: Key,
    action: Option<Action>,
) -> Vec<Effect> {
    let is_split = has_two_panes(state.width);
    let outcome = match &surface.edit {
        Some(ConfigEdit::ModelEffort(_)) => handle_model_effort(&mut surface, key, action),
        Some(ConfigEdit::ExtensionDrawer(drawer)) if !drawer.is_editing_text() => {
            handle_drawer(&mut surface, key)
        }
        Some(_) => handle_text_edit(&mut surface, key, action),
        None if surface.inline_choice.is_some() => handle_inline_choice(&mut surface, key),
        None => handle_page(&mut surface, key, is_split),
    };
    finish_config(state, surface, outcome)
}

fn handle_page(surface: &mut ConfigSurface, key: Key, is_split: bool) -> ConfigOutcome {
    surface.normalize_layout(is_split);
    if let Some(movement) = RowMove::from_key(key) {
        surface.move_rows(movement);
        return ConfigOutcome::None;
    }
    match key {
        Key::Left => surface.step_value(false, is_split),
        Key::Right => surface.step_value(true, is_split),
        Key::Esc => surface.cancel(is_split),
        Key::Ctrl('r') => surface.reset_selected(),
        Key::Char(' ') => surface.toggle_selected(),
        Key::Enter => surface.activate_selected(),
        Key::Tab | Key::BackTab => {
            surface.cycle_page(key == Key::Tab, is_split);
            ConfigOutcome::None
        }
        Key::Ctrl('s') => {
            surface.toggle_scope();
            ConfigOutcome::None
        }
        _ => ConfigOutcome::None,
    }
}

fn handle_model_effort(
    surface: &mut ConfigSurface,
    key: Key,
    action: Option<Action>,
) -> ConfigOutcome {
    let Some(ConfigEdit::ModelEffort(picker)) = &mut surface.edit else {
        return ConfigOutcome::None;
    };
    match handle_model_effort_key(picker, key, action) {
        ModelEffortKeyOutcome::Close => surface.cancel(false),
        ModelEffortKeyOutcome::Commit(commit) => {
            let scope = picker.scope;
            surface.edit = None;
            match commit {
                ModelEffortCommit::Inherit { slot } => ConfigOutcome::ResetSlot { slot, scope },
                ModelEffortCommit::Set {
                    slot,
                    model,
                    effort,
                } => ConfigOutcome::WriteMany {
                    entries: std::iter::once((slot.model_key().to_owned(), model))
                        .chain(effort.map(|effort| effort.config_entry(slot)))
                        .collect(),
                    scope,
                },
            }
        }
        ModelEffortKeyOutcome::SkipAutoMode => ConfigOutcome::None,
        ModelEffortKeyOutcome::Consumed => {
            surface.target_scope = picker.scope;
            surface.model_list_scroll = None;
            surface.editor_scroll = None;
            ConfigOutcome::None
        }
    }
}

fn handle_drawer(surface: &mut ConfigSurface, key: Key) -> ConfigOutcome {
    surface.message = None;
    if let Some(movement) = RowMove::from_key(key) {
        surface.move_rows(movement);
        return ConfigOutcome::None;
    }
    match key {
        Key::Esc => surface.cancel(false),
        Key::Enter => surface.confirm_edit(),
        Key::Left => surface.step_value(false, false),
        Key::Right | Key::Char(' ') => surface.step_value(true, false),
        Key::Ctrl('s') => {
            surface.toggle_scope();
            ConfigOutcome::None
        }
        Key::Ctrl('r') => {
            if let Some(ConfigEdit::ExtensionDrawer(drawer)) = &mut surface.edit
                && let Some(message) = drawer.remove_or_restore_focused_server()
            {
                surface.show_message(message);
            }
            ConfigOutcome::None
        }
        _ => ConfigOutcome::None,
    }
}

fn handle_text_edit(
    surface: &mut ConfigSurface,
    key: Key,
    action: Option<Action>,
) -> ConfigOutcome {
    surface.message = None;
    match key {
        Key::Esc => return surface.cancel(false),
        Key::Enter => return surface.confirm_edit(),
        Key::Ctrl('s') => surface.toggle_scope(),
        Key::Backspace => surface.edit_backspace(),
        Key::Char(character) => surface.edit_input(&character.to_string()),
        _ => {
            if let Some(editor) = surface.active_editor_mut() {
                apply_editing_key(editor, key, action);
            }
        }
    }
    ConfigOutcome::None
}

fn handle_inline_choice(surface: &mut ConfigSurface, key: Key) -> ConfigOutcome {
    match key {
        Key::Enter => return surface.confirm_inline_choice(),
        Key::Esc | Key::Char(' ') => surface.close_inline_choice(),
        _ => {
            if let Some(movement) = RowMove::from_key(key) {
                surface.move_inline_choice(movement);
            }
        }
    }
    ConfigOutcome::None
}

fn finish_config(
    state: &mut AppState,
    surface: ConfigSurface,
    outcome: ConfigOutcome,
) -> Vec<Effect> {
    let effects = match outcome {
        ConfigOutcome::Close => return Vec::new(),
        ConfigOutcome::OpenModelSlot { slot, scope } => {
            return open_config_model_slot(state, surface, slot, scope);
        }
        ConfigOutcome::OpenExtensionSetup => {
            let continuation = ExtensionSetupContinuation::ReturnToConfig {
                route: surface.route,
                scope: surface.target_scope,
            };
            let flow = ExtensionSetupFlow::new(continuation);
            state.push_overlay(Overlay::ExtensionSetup(Box::new(flow)));
            return Vec::new();
        }
        ConfigOutcome::None => Vec::new(),
        ConfigOutcome::Write { key, value, scope } => {
            vec![Effect::WriteConfig {
                entries: vec![(key, value)],
                scope,
            }]
        }
        ConfigOutcome::WriteMany { entries, scope } => {
            let session_model =
                entries
                    .iter()
                    .find(|(key, _)| key == "model")
                    .map(|(_, reference)| Effect::SetModel {
                        session: state.active_id.clone(),
                        reference: reference.clone(),
                        scope,
                    });
            [Effect::WriteConfig { entries, scope }]
                .into_iter()
                .chain(session_model)
                .collect()
        }
        ConfigOutcome::Reset { key, scope } => vec![Effect::ResetConfig {
            keys: vec![key],
            scope,
        }],
        ConfigOutcome::ResetSlot { slot, scope } => vec![Effect::ResetConfig {
            keys: vec![slot.model_key().to_owned(), slot.effort_key().to_owned()],
            scope,
        }],
        ConfigOutcome::SetModelProtocol {
            model_ref,
            protocol,
            scope,
        } => vec![Effect::SetModelProtocol {
            model_ref,
            protocol,
            scope,
        }],
        ConfigOutcome::ClearModelProtocol { model_ref, scope } => {
            vec![Effect::ClearModelProtocol { model_ref, scope }]
        }
        ConfigOutcome::Revoke(entry) => vec![Effect::RevokeGrant(entry)],
        ConfigOutcome::ApplyExtensionConfig(apply) => vec![Effect::ApplyExtensionConfig(apply)],
    };
    state.push_overlay(Overlay::Config(Box::new(surface)));
    effects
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
            Some(model) => {
                let effort = surface.snapshot.effort_name(&model, p.effort);
                crate::models::model_with_effort(&crate::models::short_model_name(&model), effort)
            }
            None => rust_i18n::t!(crate::models::strings::UNSET).to_string(),
        }
    });
    let picker = ModelEffortPicker::loading(crate::models::ModelPickerInit {
        slot,
        active_model: resolved.model,
        inherited_summary,
        initial_effort: resolved.effort,
        providers: state.provider_ids(),
        scope,
        stage: ModelEffortStage::ChooseModel,
        continuation: PickerContinuation::Close,
    });
    surface.open_model_effort(picker);
    state.push_overlay(Overlay::Config(Box::new(surface)));
    vec![Effect::LoadModels {
        provider_filter: None,
    }]
}
