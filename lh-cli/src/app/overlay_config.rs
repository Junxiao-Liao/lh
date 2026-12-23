use super::{
    effect::Effect,
    overlay_input::handle_inline_editor_key,
    state::{AppState, ConfigOpenTarget, Overlay},
};
use crate::{
    config::{ConfigEdit, ConfigOutcome, ConfigSurface},
    keymap::Action,
    login::{LoginContinuation, LoginFlow, LoginOutcome},
    models::{
        ModelEffortCommit, ModelEffortKeyOutcome, ModelEffortPicker, ModelEffortStage,
        PickerContinuation, format_effort, handle_model_effort_key,
    },
    terminal::Key,
};

pub(super) fn handle_config(
    state: &mut AppState,
    mut surface: ConfigSurface,
    key: Key,
    action: Option<Action>,
) -> Vec<Effect> {
    if matches!(surface.edit, Some(ConfigEdit::ModelEffort(_))) {
        if let Some(ConfigEdit::ModelEffort(picker)) = &mut surface.edit {
            match handle_model_effort_key(picker, key, action) {
                ModelEffortKeyOutcome::Close => {
                    surface.cancel();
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
        return Vec::new();
    }

    if matches!(surface.edit, Some(ConfigEdit::ExtensionDrawer(_))) {
        let is_editing_text = matches!(
            &surface.edit,
            Some(ConfigEdit::ExtensionDrawer(drawer)) if drawer.is_editing_text()
        );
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
            _ => {}
        }
        state.push_overlay(Overlay::Config(Box::new(surface)));
        return Vec::new();
    }

    if surface.edit.is_some() {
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
        return Vec::new();
    }

    if surface.inline_choice.is_some() {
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
        return Vec::new();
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
        _ => {}
    }

    match key {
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
            let provider_names: Vec<String> =
                state.providers.iter().map(|p| p.id.clone()).collect();
            let picker = ModelEffortPicker::loading(
                slot,
                resolved.model,
                inherited_summary,
                resolved.effort,
                provider_names,
                scope,
                ModelEffortStage::ChooseModel,
                PickerContinuation::Close,
            );
            surface.open_model_effort(picker);
            state.push_overlay(Overlay::Config(Box::new(surface)));
            vec![Effect::LoadConfigModelSlot { slot, scope }]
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
            surface.message = None;
            state.push_overlay(Overlay::Config(Box::new(surface)));
            Vec::new()
        }
    }
}

pub(super) fn handle_login(
    state: &mut AppState,
    mut flow: LoginFlow,
    key: Key,
    action: Option<Action>,
) -> Vec<Effect> {
    if matches!(key, Key::Esc) {
        if matches!(flow.cancel(), LoginOutcome::Close) {
            return cancel_login_continuation(flow.continuation);
        }
        state.push_overlay(Overlay::Login(flow));
        return Vec::new();
    }
    if let crate::login::LoginStage::CustomProvider(form) = &mut flow.stage {
        match form.dialog.handle_key(key) {
            crate::ui::FormOutcome::Submitted(values) => {
                let spec = crate::login::CustomProviderForm::spec_from_values(&values);
                state.push_overlay(Overlay::Login(flow));
                return vec![Effect::CreateCustomProvider(spec)];
            }
            crate::ui::FormOutcome::Cancelled => {
                if matches!(flow.cancel(), LoginOutcome::Close) {
                    return cancel_login_continuation(flow.continuation);
                }
                state.push_overlay(Overlay::Login(flow));
                return Vec::new();
            }
            crate::ui::FormOutcome::Consumed | crate::ui::FormOutcome::Ignored => {
                state.push_overlay(Overlay::Login(flow));
                return Vec::new();
            }
        }
    }
    if let Some(editor) = flow.active_editor_mut()
        && handle_inline_editor_key(editor, key, action)
    {
        flow.sync_filter();
        state.push_overlay(Overlay::Login(flow));
        return Vec::new();
    }
    match key {
        Key::Up => flow.move_up(),
        Key::Down => flow.move_down(),
        Key::Backspace => flow.backspace(),
        Key::Char(character) => flow.input(&character.to_string()),
        Key::Enter => {
            let outcome = flow.confirm();
            return match outcome {
                LoginOutcome::StoreKey { provider_id, key } => {
                    state.push_overlay(Overlay::Login(flow));
                    vec![Effect::StoreApiKey {
                        provider: provider_id,
                        key,
                    }]
                }
                LoginOutcome::Remove {
                    provider_id,
                    method,
                } => {
                    state.push_overlay(Overlay::Login(flow));
                    vec![Effect::RemoveCredential {
                        provider: provider_id,
                        method,
                    }]
                }
                LoginOutcome::BeginSubscription {
                    provider_id,
                    method,
                } => {
                    state.push_overlay(Overlay::Login(flow));
                    vec![Effect::BeginSubscription {
                        provider: provider_id,
                        method,
                    }]
                }
                LoginOutcome::CreateCustomProvider(spec) => {
                    state.push_overlay(Overlay::Login(flow));
                    vec![Effect::CreateCustomProvider(spec)]
                }
                LoginOutcome::Close => cancel_login_continuation(flow.continuation),
                LoginOutcome::None => {
                    state.push_overlay(Overlay::Login(flow));
                    Vec::new()
                }
            };
        }
        _ => {}
    }
    state.push_overlay(Overlay::Login(flow));
    Vec::new()
}

pub(super) fn cancel_login_continuation(continuation: LoginContinuation) -> Vec<Effect> {
    match continuation {
        LoginContinuation::Close | LoginContinuation::ReturnToOnboarding => Vec::new(),
        LoginContinuation::ReturnToConfig {
            route,
            scope,
            onboarding_entry_page,
        } => vec![Effect::LoadConfig(Some(ConfigOpenTarget {
            route,
            scope,
            onboarding_entry_page,
            status_message: None,
        }))],
    }
}

fn close_extension_setup(
    continuation: crate::extension_setup::ExtensionSetupContinuation,
) -> Vec<Effect> {
    match continuation {
        crate::extension_setup::ExtensionSetupContinuation::Close
        | crate::extension_setup::ExtensionSetupContinuation::ReturnToOnboarding => Vec::new(),
        crate::extension_setup::ExtensionSetupContinuation::ReturnToConfig {
            route,
            scope,
            onboarding_entry_page,
        } => vec![Effect::LoadConfig(Some(ConfigOpenTarget {
            route,
            scope,
            onboarding_entry_page,
            status_message: None,
        }))],
    }
}

pub(super) fn handle_extension_setup(
    state: &mut AppState,
    mut flow: crate::extension_setup::ExtensionSetupFlow,
    key: Key,
) -> Vec<Effect> {
    use crate::extension_setup::ExtensionSetupOutcome;
    match flow.handle_key(key) {
        ExtensionSetupOutcome::None => {
            state.push_overlay(Overlay::ExtensionSetup(Box::new(flow)));
            Vec::new()
        }
        ExtensionSetupOutcome::Close => close_extension_setup(flow.continuation),
        ExtensionSetupOutcome::OpenAiAuthoring => {
            state.drop_suspended_onboarding();
            if let Some(session) = state.active_session_mut() {
                session.composer.set_text("/extension-authoring ");
            }
            Vec::new()
        }
        ExtensionSetupOutcome::CreateCustomProvider(spec) => {
            state.push_overlay(Overlay::ExtensionSetup(Box::new(flow)));
            vec![Effect::CreateCustomProvider(spec)]
        }
        ExtensionSetupOutcome::CreateStarter { spec, scope } => {
            state.push_overlay(Overlay::ExtensionSetup(Box::new(flow)));
            vec![Effect::CreateStarterExtension { spec, scope }]
        }
        ExtensionSetupOutcome::Install { source, scope } => {
            state.push_overlay(Overlay::ExtensionSetup(Box::new(flow)));
            vec![Effect::InstallExtension { source, scope }]
        }
    }
}
