use lh_core::api::config::WriteScope;

use super::{
    handle_overlay,
    onboarding::maybe_load_onboarding_step_models,
    pointer_targets::{handle_config_click, handle_form_click, handle_prompt_click},
};
use crate::{
    app::{
        effect::Effect,
        state::{AppState, Overlay},
    },
    config::ConfigEdit,
    models::{select_effort_option, select_model_row},
    onboarding::{OnboardingStep, SetupFocus},
    terminal::Key,
    ui::HitTarget,
};

pub(crate) fn handle_overlay_click(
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
        HitTarget::ApprovalChoice(_)
        | HitTarget::QuestionTab(_)
        | HitTarget::QuestionOption(_)
        | HitTarget::QuestionNote
        | HitTarget::TrustChoice(_) => {
            return handle_prompt_click(state, target, activate);
        }
        HitTarget::ConfigRailPage(_)
        | HitTarget::ConfigChoiceRow(_)
        | HitTarget::ConfigBodyRow(_)
        | HitTarget::ConfigScope(_) => {
            return handle_config_click(state, target, activate);
        }
        HitTarget::FormField(_)
        | HitTarget::FormChoiceOption { .. }
        | HitTarget::FormToggleOption { .. }
        | HitTarget::FormSubmit
        | HitTarget::FormCancel => {
            return handle_form_click(state, target);
        }
        HitTarget::ModelRow(index) => match state.active_overlay_mut() {
            Some(Overlay::ModelEffort(picker)) => activate |= select_model_row(picker, index),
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
        HitTarget::SubtaskRow(index) => {
            if let Some(Overlay::Subtask(flow)) = state.active_overlay_mut()
                && let crate::subtask::SubtaskStage::SelectAgent { selection, .. } = &mut flow.stage
            {
                let was_selected = selection.selected_position() == index;
                selection.select_position(index);
                activate |= was_selected;
            }
        }
        HitTarget::DynamicWorkflowRow(index) => {
            if let Some(Overlay::DynamicWorkflow(flow)) = state.active_overlay_mut()
                && let crate::dynamic_workflows::DynamicWorkflowStage::SelectDynamicWorkflow {
                    selection,
                    ..
                } = &mut flow.stage
            {
                let was_selected = selection.selected_position() == index;
                selection.select_position(index);
                activate |= was_selected;
            }
        }
        HitTarget::DeepResearchRow(index) => {
            if let Some(Overlay::DeepResearch(flow)) = state.active_overlay_mut()
                && let crate::deep_research::DeepResearchStage::SelectDepth { selection, .. } =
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
        HitTarget::ActionHint(index) => {
            if let Some(Overlay::Config(surface)) = state.active_overlay() {
                if let Some(key) =
                    crate::config::config_hint_key(surface, state.width >= 100, index)
                        .and_then(config_key_from_hint)
                {
                    return handle_overlay(state, key);
                }
                activate = false;
            } else {
                activate = true;
            }
        }
        HitTarget::ChipOption { .. } => activate = true,
        HitTarget::SkillRow(index) => {
            if let Some(Overlay::Skills(view)) = state.active_overlay_mut() {
                let was_selected = view.selected == index;
                view.select(index);
                activate |= was_selected;
            }
        }
        HitTarget::SkillPrefill => return handle_overlay(state, Key::Enter),
        HitTarget::SkillRefresh => return handle_overlay(state, Key::Char('r')),
        HitTarget::SkillClose => return handle_overlay(state, Key::Esc),
        HitTarget::OverlayKey(key) => return handle_overlay(state, key),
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
