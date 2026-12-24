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
    target: &HitTarget,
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
    match *target {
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
        HitTarget::ModelRow(index) => activate |= click_model_row(state, index),
        HitTarget::ModelEffortOption(index) => {
            click_effort_option(state, index);
            activate = false;
        }
        HitTarget::OnboardingStep(index) => {
            if let Some(effects) = click_onboarding_step(state, index) {
                return effects;
            }
            activate = false;
        }
        HitTarget::OnboardingRow(index) => {
            activate |= click_onboarding_row(state, index);
        }
        HitTarget::TreeRow(index)
        | HitTarget::TreeFoldToggle(index)
        | HitTarget::TreeFilter(index) => {
            activate |= click_tree_target(state, target, index);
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
        HitTarget::ExtensionSetupRow(_)
        | HitTarget::SessionRow(_)
        | HitTarget::LoginRow(_)
        | HitTarget::SubtaskRow(_)
        | HitTarget::DynamicWorkflowRow(_)
        | HitTarget::DeepResearchRow(_)
        | HitTarget::SkillRow(_) => {
            activate |= click_selection_row(state, target);
        }
        HitTarget::ChipOption { group: 0, index } => {
            click_scope_chip(state, index);
            activate = false;
        }
        HitTarget::ActionHint(index) => return click_action_hint(state, index),
        HitTarget::ChipOption { .. } => activate = true,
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

fn click_action_hint(state: &mut AppState, index: usize) -> Vec<Effect> {
    if let Some(Overlay::Config(surface)) = state.active_overlay() {
        if let Some(key) = crate::config::config_hint_key(surface, state.width >= 100, index)
            .and_then(config_key_from_hint)
        {
            return handle_overlay(state, key);
        }
        return Vec::new();
    }
    handle_overlay(state, Key::Enter)
}

fn click_onboarding_row(state: &mut AppState, index: usize) -> bool {
    let Some(Overlay::Onboarding(flow)) = state.active_overlay_mut() else {
        return false;
    };
    let was_selected = matches!(flow.focus, SetupFocus::Content) && flow.content_index == index;
    flow.focus = SetupFocus::Content;
    flow.content_index = index;
    was_selected
        || flow.in_hub
        || matches!(
            flow.current,
            OnboardingStep::Subagents | OnboardingStep::Extensions
        )
}

fn click_tree_target(state: &mut AppState, target: &HitTarget, index: usize) -> bool {
    let Some(Overlay::Tree(tree)) = state.active_overlay_mut() else {
        return false;
    };
    match target {
        HitTarget::TreeRow(_) => {
            let was_selected = tree.selected == index;
            tree.selected = index.min(tree.rows.len().saturating_sub(1));
            was_selected
        }
        HitTarget::TreeFoldToggle(_) => {
            tree.selected = index.min(tree.rows.len().saturating_sub(1));
            if tree.rows.get(index).is_some_and(|row| row.folded) {
                tree.unfold_or_child();
            } else {
                tree.fold_or_parent();
            }
            false
        }
        HitTarget::TreeFilter(_) => {
            if let Some(filter) = crate::tree::TreeFilterMode::ALL.get(index).copied() {
                tree.set_filter(filter);
            }
            false
        }
        _ => false,
    }
}

fn click_scope_chip(state: &mut AppState, index: usize) {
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

fn click_model_row(state: &mut AppState, index: usize) -> bool {
    match state.active_overlay_mut() {
        Some(Overlay::ModelEffort(picker)) => select_model_row(picker, index),
        Some(Overlay::Onboarding(flow)) => {
            let content_focused = matches!(flow.focus, SetupFocus::Content);
            flow.focus = SetupFocus::Content;
            flow.model_picker
                .as_mut()
                .is_some_and(|picker| content_focused && select_model_row(picker, index))
        }
        Some(Overlay::Config(surface)) => match &mut surface.edit {
            Some(ConfigEdit::ModelEffort(picker)) => select_model_row(picker, index),
            _ => false,
        },
        _ => false,
    }
}

fn click_effort_option(state: &mut AppState, index: usize) {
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
}

fn click_onboarding_step(state: &mut AppState, index: usize) -> Option<Vec<Effect>> {
    let step = OnboardingStep::ALL.get(index).copied()?;
    if !matches!(state.active_overlay(), Some(Overlay::Onboarding(_))) {
        return None;
    }
    let Some(Overlay::Onboarding(mut flow)) = state.pop_overlay() else {
        return None;
    };
    if step == OnboardingStep::Extensions {
        state.push_overlay(Overlay::Onboarding(flow));
        state.push_overlay(Overlay::ExtensionSetup(Box::new(
            crate::extension_setup::ExtensionSetupFlow::new(
                crate::extension_setup::ExtensionSetupContinuation::ReturnToOnboarding,
            ),
        )));
        return Some(Vec::new());
    }
    flow.jump_to(step);
    let effects = maybe_load_onboarding_step_models(state, &mut flow);
    state.push_overlay(Overlay::Onboarding(flow));
    Some(effects)
}

fn click_selection_row(state: &mut AppState, target: &HitTarget) -> bool {
    match (target, state.active_overlay_mut()) {
        (HitTarget::ExtensionSetupRow(index), Some(Overlay::ExtensionSetup(flow))) => {
            let was_selected = flow.selection.selected_position() == *index;
            flow.selection.select_position(*index);
            was_selected
        }
        (HitTarget::SessionRow(index), Some(Overlay::SessionPicker(picker))) => {
            let was_selected = picker.selection.selected_position() == *index;
            picker.selection.select_position(*index);
            was_selected
        }
        (HitTarget::LoginRow(index), Some(Overlay::Login(flow))) => {
            if let crate::login::LoginStage::SelectProvider { selection, .. } = &mut flow.stage {
                let was_selected = selection.selected_position() == *index;
                selection.select_position(*index);
                was_selected
            } else {
                false
            }
        }
        (HitTarget::SubtaskRow(index), Some(Overlay::Subtask(flow))) => {
            if let crate::subtask::SubtaskStage::SelectAgent { selection, .. } = &mut flow.stage {
                let was_selected = selection.selected_position() == *index;
                selection.select_position(*index);
                was_selected
            } else {
                false
            }
        }
        (HitTarget::DynamicWorkflowRow(index), Some(Overlay::DynamicWorkflow(flow))) => {
            if let crate::dynamic_workflows::DynamicWorkflowStage::SelectDynamicWorkflow {
                selection,
                ..
            } = &mut flow.stage
            {
                let was_selected = selection.selected_position() == *index;
                selection.select_position(*index);
                was_selected
            } else {
                false
            }
        }
        (HitTarget::DeepResearchRow(index), Some(Overlay::DeepResearch(flow))) => {
            if let crate::deep_research::DeepResearchStage::SelectDepth { selection, .. } =
                &mut flow.stage
            {
                let was_selected = selection.selected_position() == *index;
                selection.select_position(*index);
                was_selected
            } else {
                false
            }
        }
        (HitTarget::SkillRow(index), Some(Overlay::Skills(view))) => {
            let was_selected = view.selected == *index;
            view.select(*index);
            was_selected
        }
        _ => false,
    }
}
