use lh_core::WriteScope;

use super::{
    effect::Effect,
    overlay_input::handle_overlay,
    overlay_onboarding::maybe_load_onboarding_step_models,
    state::{AppState, Overlay},
};
use crate::{
    config::ConfigEdit,
    models::{select_effort_option, select_model_row},
    onboarding::{OnboardingStep, SetupFocus},
    terminal::{Key, MouseAction},
    ui::{HitTarget, is_approval_in_grace},
};

pub fn handle_overlay_mouse(state: &mut AppState, action: MouseAction) -> Vec<Effect> {
    let step = 3usize;
    match (state.active_overlay_mut(), action) {
        (Some(Overlay::Help { scroll }), MouseAction::ScrollUp)
        | (Some(Overlay::Diff { scroll, .. }), MouseAction::ScrollUp)
        | (Some(Overlay::Context { scroll, .. }), MouseAction::ScrollUp)
        | (Some(Overlay::TaskOutput { scroll, .. }), MouseAction::ScrollUp)
        | (Some(Overlay::Approval { scroll, .. }), MouseAction::ScrollUp)
        | (Some(Overlay::Trust { scroll, .. }), MouseAction::ScrollUp) => {
            *scroll = scroll.saturating_sub(step);
        }
        (Some(Overlay::Help { scroll }), MouseAction::ScrollDown)
        | (Some(Overlay::Diff { scroll, .. }), MouseAction::ScrollDown)
        | (Some(Overlay::Context { scroll, .. }), MouseAction::ScrollDown)
        | (Some(Overlay::TaskOutput { scroll, .. }), MouseAction::ScrollDown)
        | (Some(Overlay::Approval { scroll, .. }), MouseAction::ScrollDown)
        | (Some(Overlay::Trust { scroll, .. }), MouseAction::ScrollDown) => {
            *scroll = scroll.saturating_add(step);
        }
        (Some(Overlay::Question { view, .. }), MouseAction::ScrollUp) => {
            view.scroll_up(step);
        }
        (Some(Overlay::Question { view, .. }), MouseAction::ScrollDown) => {
            view.scroll_down(step);
        }
        (Some(Overlay::StudyOffer(offer)), MouseAction::ScrollUp) => {
            offer.scroll = offer.scroll.saturating_sub(step);
        }
        (Some(Overlay::Btw(overlay)), MouseAction::ScrollUp) => {
            overlay.scroll = overlay.scroll.saturating_sub(step);
        }
        (Some(Overlay::StudyOffer(offer)), MouseAction::ScrollDown) => {
            offer.scroll = offer.scroll.saturating_add(step);
        }
        (Some(Overlay::Btw(overlay)), MouseAction::ScrollDown) => {
            overlay.scroll = overlay.scroll.saturating_add(step);
        }
        _ => {}
    }
    Vec::new()
}

pub fn clamp_overlay_primary_scroll(
    state: &mut AppState,
    effective_offset: usize,
    max_offset: usize,
) {
    match state.active_overlay_mut() {
        Some(Overlay::Help { scroll })
        | Some(Overlay::Diff { scroll, .. })
        | Some(Overlay::Context { scroll, .. })
        | Some(Overlay::TaskOutput { scroll, .. })
        | Some(Overlay::Approval { scroll, .. })
        | Some(Overlay::Trust { scroll, .. }) => *scroll = (*scroll).min(max_offset),
        Some(Overlay::Question { view, .. }) => view.clamp_scroll(effective_offset, max_offset),
        Some(Overlay::StudyOffer(offer)) => offer.scroll = offer.scroll.min(max_offset),
        Some(Overlay::Btw(overlay)) => overlay.scroll = overlay.scroll.min(max_offset),
        Some(Overlay::Onboarding(flow)) => flow.scroll = flow.scroll.min(max_offset),
        Some(Overlay::Skills(view)) => view.clamp_scroll(max_offset),
        _ => {}
    }
}

pub fn set_overlay_primary_scroll(state: &mut AppState, offset: usize) {
    match state.active_overlay_mut() {
        Some(Overlay::Help { scroll })
        | Some(Overlay::Diff { scroll, .. })
        | Some(Overlay::Context { scroll, .. })
        | Some(Overlay::TaskOutput { scroll, .. })
        | Some(Overlay::Approval { scroll, .. })
        | Some(Overlay::Trust { scroll, .. }) => *scroll = offset,
        Some(Overlay::Question { view, .. }) => view.set_scroll(offset),
        Some(Overlay::StudyOffer(offer)) => offer.scroll = offset,
        Some(Overlay::Btw(overlay)) => overlay.scroll = offset,
        Some(Overlay::Onboarding(flow)) => flow.scroll = offset,
        Some(Overlay::Skills(view)) => view.set_scroll(offset),
        _ => {}
    }
}

pub fn set_overlay_list_scroll(state: &mut AppState, offset: usize) {
    match state.active_overlay_mut() {
        Some(Overlay::Tree(tree)) => tree.set_scroll(offset),
        Some(Overlay::Plan(editor)) => editor.set_scroll(offset),
        Some(Overlay::SessionPicker(picker)) => picker.set_scroll(offset),
        Some(Overlay::Login(flow)) => flow.set_scroll(offset),
        Some(Overlay::Subtask(flow)) => flow.set_scroll(offset),
        Some(Overlay::Workflow(flow)) => flow.set_scroll(offset),
        Some(Overlay::Research(flow)) => flow.set_scroll(offset),
        Some(Overlay::ModelEffort(picker)) => picker.set_list_scroll(offset),
        Some(Overlay::Onboarding(flow)) => {
            if flow.current == OnboardingStep::Model
                && let Some(picker) = flow.model_picker.as_mut()
            {
                picker.set_list_scroll(offset);
            }
        }
        _ => {}
    }
}

pub fn handle_overlay_click(
    state: &mut AppState,
    target: HitTarget,
    is_double: bool,
) -> Vec<Effect> {
    if matches!(state.active_overlay(), Some(Overlay::Onboarding(flow)) if flow.confirm_quit) {
        return match target {
            HitTarget::OnboardingQuitStay => handle_overlay(state, Key::Esc),
            HitTarget::OnboardingQuitExit => handle_overlay(state, Key::Enter),
            _ => Vec::new(),
        };
    }
    let mut activate = is_double;
    match target {
        HitTarget::HelpShortcut => {
            state.push_overlay(Overlay::Help { scroll: 0 });
            return Vec::new();
        }
        HitTarget::HelpCommand(command) => {
            state.clear_overlays();
            if let Some(session) = state.active_session_mut() {
                session.composer.set_text(&format!("/{command} "));
                session.menu = None;
            }
            return Vec::new();
        }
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
                        super::overlay_prompt::finish_question(state);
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
            activate = false;
        }
        HitTarget::QuestionNote => {
            if let Some(Overlay::Question { view, .. }) = state.active_overlay_mut() {
                view.open_note();
            }
            activate = false;
        }
        HitTarget::TrustChoice(index) => {
            if let Some(Overlay::Trust { selection, .. }) = state.active_overlay_mut() {
                selection.select_position(index);
            }
            activate = true;
        }
        HitTarget::StudyOfferChoice(index) => {
            if let Some(Overlay::StudyOffer(offer)) = state.active_overlay_mut() {
                offer.selection.select_position(index);
            }
            activate = true;
        }
        HitTarget::ModelRow(index) => match state.active_overlay_mut() {
            Some(Overlay::ModelEffort(picker)) => {
                activate |= select_model_row(picker, index);
            }
            Some(Overlay::Onboarding(flow)) => {
                let content_focused = matches!(flow.focus, SetupFocus::Content);
                flow.focus = SetupFocus::Content;
                if let Some(picker) = &mut flow.model_picker {
                    activate |= content_focused && select_model_row(picker, index);
                }
            }
            Some(Overlay::Config(surface)) => {
                if let Some(ConfigEdit::ModelEffort(picker)) = &mut surface.edit {
                    activate |= select_model_row(picker, index);
                }
            }
            _ => {}
        },
        HitTarget::ModelEffortOption(index) => {
            match state.active_overlay_mut() {
                Some(Overlay::ModelEffort(picker)) => select_effort_option(picker, index),
                Some(Overlay::Onboarding(flow)) => {
                    flow.focus = SetupFocus::Content;
                    if let Some(picker) = &mut flow.model_picker {
                        select_effort_option(picker, index);
                    }
                }
                Some(Overlay::Config(surface)) => {
                    if let Some(ConfigEdit::ModelEffort(picker)) = &mut surface.edit {
                        select_effort_option(picker, index);
                    }
                }
                _ => {}
            }
            activate = false;
        }
        HitTarget::OnboardingStep(index) => {
            if let Some(step) = OnboardingStep::ALL.get(index).copied()
                && matches!(state.active_overlay(), Some(Overlay::Onboarding(_)))
                && let Some(Overlay::Onboarding(mut flow)) = state.pop_overlay()
            {
                if step == OnboardingStep::Extensions {
                    state.push_overlay(Overlay::Onboarding(flow));
                    state.push_overlay(Overlay::ExtensionSetup(Box::new(
                        crate::extension_setup::ExtensionSetupFlow::new(
                            crate::extension_setup::ExtensionSetupContinuation::ReturnToOnboarding,
                        ),
                    )));
                    return Vec::new();
                }
                flow.jump_to(step);
                let effects = maybe_load_onboarding_step_models(state, &mut flow);
                state.push_overlay(Overlay::Onboarding(flow));
                return effects;
            }
            activate = false;
        }
        HitTarget::OnboardingRow(index) => {
            if let Some(Overlay::Onboarding(flow)) = state.active_overlay_mut() {
                let was_selected =
                    matches!(flow.focus, SetupFocus::Content) && flow.content_index == index;
                flow.focus = SetupFocus::Content;
                flow.content_index = index;
                activate |= was_selected
                    || flow.in_hub
                    || matches!(
                        flow.current,
                        OnboardingStep::Subagents | OnboardingStep::Extensions
                    );
            }
        }
        HitTarget::ExtensionSetupRow(index) => {
            if let Some(Overlay::ExtensionSetup(flow)) = state.active_overlay_mut() {
                let was_selected = flow.selection.selected_position() == index;
                flow.selection.select_position(index);
                activate |= was_selected;
            }
        }
        HitTarget::ConfigRailPage(index) => {
            let split = state.width >= 100;
            if let Some(Overlay::Config(surface)) = state.active_overlay_mut()
                && surface.edit.is_none()
            {
                surface.select_rail_page(index, split);
            }
            activate = false;
        }
        HitTarget::ConfigChoiceRow(index) => {
            if let Some(Overlay::Config(surface)) = state.active_overlay_mut()
                && let Some(
                    ConfigEdit::Choice { selection, .. }
                    | ConfigEdit::ModelProtocolChoice { selection, .. },
                ) = &mut surface.edit
            {
                selection.select_position(index);
                activate = true;
            }
        }
        HitTarget::ConfigBodyRow(index) => {
            let mut toggle = false;
            if let Some(Overlay::Config(surface)) = state.active_overlay_mut() {
                let was_selected = surface.route != crate::config::ConfigRoute::Hub
                    && surface.selection.selected_position() == index;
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
                            | crate::config::ConfigItemAction::ToggleAcpAgent { .. }
                            | crate::config::ConfigItemAction::ToggleToolInList { .. }
                    )
                });
                activate |= was_selected && !toggle;
            }
            if toggle {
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
            activate = false;
        }
        HitTarget::TreeRow(index) => {
            if let Some(Overlay::Tree(tree)) = state.active_overlay_mut() {
                let was_selected = tree.selected == index;
                tree.selected = index.min(tree.rows.len().saturating_sub(1));
                activate |= was_selected;
            }
        }
        HitTarget::TreeFoldToggle(index) => {
            if let Some(Overlay::Tree(tree)) = state.active_overlay_mut() {
                tree.selected = index.min(tree.rows.len().saturating_sub(1));
                if tree.rows.get(index).is_some_and(|row| row.folded) {
                    tree.unfold_or_child();
                } else {
                    tree.fold_or_parent();
                }
                activate = false;
            }
        }
        HitTarget::TreeFilter(index) => {
            if let Some(Overlay::Tree(tree)) = state.active_overlay_mut()
                && let Some(filter) = crate::tree::TreeFilterMode::ALL.get(index).copied()
            {
                tree.set_filter(filter);
                activate = false;
            }
        }
        HitTarget::SessionRow(index) => {
            if let Some(Overlay::SessionPicker(picker)) = state.active_overlay_mut() {
                let was_selected = picker.selection.selected_position() == index;
                picker.selection.select_position(index);
                activate |= was_selected;
            }
        }
        HitTarget::PlanRow(index) => {
            if let Some(Overlay::Plan(editor)) = state.active_overlay_mut()
                && index < editor.entries.len()
            {
                let was_selected = editor.selected == index;
                editor.selected = index;
                activate |= was_selected;
            }
        }
        HitTarget::PlanStatusToggle(index) => {
            if let Some(Overlay::Plan(editor)) = state.active_overlay_mut()
                && index < editor.entries.len()
            {
                editor.selected = index;
                return handle_overlay(state, Key::Char(' '));
            }
        }
        HitTarget::LoginRow(index) => {
            if let Some(Overlay::Login(flow)) = state.active_overlay_mut()
                && let crate::login::LoginStage::SelectProvider { selection, .. } = &mut flow.stage
            {
                let was_selected = selection.selected_position() == index;
                selection.select_position(index);
                activate |= was_selected;
            }
        }
        HitTarget::LoginChoiceRow(_) => {
            activate = false;
        }
        HitTarget::FormField(field) => {
            match state.active_overlay_mut() {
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
            }
            activate = false;
        }
        HitTarget::FormChoiceOption { field, option } => {
            match state.active_overlay_mut() {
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
            }
            activate = false;
        }
        HitTarget::FormToggleOption { field, option } => {
            match state.active_overlay_mut() {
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
            }
            activate = false;
        }
        HitTarget::FormSubmit => {
            if matches!(
                state.active_overlay(),
                Some(Overlay::Login(_) | Overlay::ExtensionSetup(_))
            ) {
                return handle_overlay(state, Key::CtrlEnter);
            }
            activate = false;
        }
        HitTarget::FormCancel => {
            if matches!(
                state.active_overlay(),
                Some(Overlay::Login(_) | Overlay::ExtensionSetup(_))
            ) {
                return handle_overlay(state, Key::Esc);
            }
            activate = false;
        }
        HitTarget::SubtaskRow(index) => {
            if let Some(Overlay::Subtask(flow)) = state.active_overlay_mut()
                && let crate::subtask::SubtaskStage::SelectAgent { selection, .. } = &mut flow.stage
            {
                let was_selected = selection.selected_position() == index;
                selection.select_position(index);
                activate |= was_selected;
            }
        }
        HitTarget::WorkflowRow(index) => {
            if let Some(Overlay::Workflow(flow)) = state.active_overlay_mut()
                && let crate::workflows::WorkflowStage::SelectWorkflow { selection, .. } =
                    &mut flow.stage
            {
                let was_selected = selection.selected_position() == index;
                selection.select_position(index);
                activate |= was_selected;
            }
        }
        HitTarget::ResearchRow(index) => {
            if let Some(Overlay::Research(flow)) = state.active_overlay_mut()
                && let crate::research::ResearchStage::SelectDepth { selection, .. } =
                    &mut flow.stage
            {
                let was_selected = selection.selected_position() == index;
                selection.select_position(index);
                activate |= was_selected;
            }
        }
        HitTarget::ChipOption { group: 0, index } => {
            let scope = if index == 0 {
                WriteScope::Project
            } else {
                WriteScope::Global
            };
            match state.active_overlay_mut() {
                Some(Overlay::ModelEffort(picker)) => picker.scope = scope,
                Some(Overlay::Onboarding(flow)) => {
                    flow.scope = scope;
                    if let Some(picker) = &mut flow.model_picker {
                        picker.scope = scope;
                    }
                }
                _ => {}
            }
            activate = false;
        }
        HitTarget::SegmentedOption { group: 1, index } => {
            if let Some(Overlay::Onboarding(flow)) = state.active_overlay()
                && flow.current == OnboardingStep::Subagents
            {
                let scope = flow.scope;
                let value = if index == 0 {
                    Some("lh".to_owned())
                } else {
                    state
                        .acp_agents
                        .iter()
                        .filter(|agent| agent.enabled)
                        .nth(index.saturating_sub(1))
                        .map(|agent| agent.name.clone())
                };
                if let Some(value) = value {
                    return vec![Effect::WriteSetting {
                        key: "subagents.backend".to_owned(),
                        value,
                        scope,
                    }];
                }
            }
            activate = false;
        }
        HitTarget::ActionHint(index) => {
            if let Some(Overlay::Config(surface)) = state.active_overlay() {
                if let Some(key) = crate::config::config_hint_key(surface, state.width >= 100, index)
                    .and_then(config_key_from_hint)
                {
                    return handle_overlay(state, key);
                }
                activate = false;
            } else {
                activate = true;
            }
        }
        HitTarget::ChipOption { .. } | HitTarget::SegmentedOption { .. } => {
            activate = true;
        }
        HitTarget::SkillRow(index) => {
            if let Some(Overlay::Skills(view)) = state.active_overlay_mut() {
                let was_selected = view.selected == index;
                view.select(index);
                activate |= was_selected;
            }
        }
        HitTarget::SkillPrefill => {
            return handle_overlay(state, Key::Enter);
        }
        HitTarget::SkillRefresh => {
            return handle_overlay(state, Key::Char('r'));
        }
        HitTarget::SkillClose => {
            return handle_overlay(state, Key::Esc);
        }
        HitTarget::OverlayKey(key) => {
            return handle_overlay(state, key);
        }
        _ => activate = false,
    }
    if activate {
        handle_overlay(state, Key::Enter)
    } else {
        Vec::new()
    }
}

fn config_key_from_hint(key: &str) -> Option<Key> {
    match key {
        "enter" => Some(Key::Enter),
        "esc" => Some(Key::Esc),
        "space" => Some(Key::Char(' ')),
        "ctrl+s" => Some(Key::Ctrl('s')),
        "ctrl+r" => Some(Key::Ctrl('r')),
        "tab" => Some(Key::Tab),
        "left" => Some(Key::Left),
        "right" => Some(Key::Right),
        _ => None,
    }
}
