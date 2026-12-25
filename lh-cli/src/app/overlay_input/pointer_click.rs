use lh_core::api::config::WriteScope;

use super::{
    handle_overlay,
    pointer_targets::{handle_config_click, handle_form_click},
};
use crate::{
    app::{
        effect::Effect,
        state::{AppState, Overlay},
    },
    config::ConfigEdit,
    models::{select_effort_option, select_model_row},
    terminal::Key,
    ui::HitTarget,
};

pub(crate) fn handle_overlay_click(
    state: &mut AppState,
    target: &HitTarget,
    is_double: bool,
) -> Vec<Effect> {
    if let Some(Overlay::Onboarding(flow)) = state.active_overlay_mut()
        && flow.quit_question.is_some()
    {
        let HitTarget::OnboardingQuit(choice) = *target else {
            return Vec::new();
        };
        flow.quit_question = Some(choice);
        return handle_overlay(state, Key::Enter);
    }
    let mut activate = is_double;
    match *target {
        HitTarget::ConfigRailPage(_)
        | HitTarget::ConfigChoiceRow(_)
        | HitTarget::ConfigBodyRow(_) => {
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
        HitTarget::Scope(scope) => {
            click_scope(state, scope);
            activate = false;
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

fn click_onboarding_row(state: &mut AppState, row: usize) -> bool {
    let Some(Overlay::Onboarding(flow)) = state.active_overlay_mut() else {
        return false;
    };
    let was_selected = flow.selected_row() == row;
    flow.select_row(row);
    was_selected || flow.open_choice.is_none()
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

fn click_scope(state: &mut AppState, scope: WriteScope) {
    match state.active_overlay_mut() {
        Some(Overlay::ModelEffort(picker)) => picker.scope = scope,
        Some(Overlay::Onboarding(flow)) => flow.scope = scope,
        Some(Overlay::Config(surface)) => surface.set_scope(scope),
        _ => {}
    }
}

fn click_model_row(state: &mut AppState, index: usize) -> bool {
    match state.active_overlay_mut() {
        Some(Overlay::ModelEffort(picker)) => select_model_row(picker, index),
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
        Some(Overlay::Config(surface)) => {
            if let Some(ConfigEdit::ModelEffort(picker)) = &mut surface.edit {
                select_effort_option(picker, index);
            }
        }
        _ => {}
    }
}

fn click_selection_row(state: &mut AppState, target: &HitTarget) -> bool {
    match (target, state.active_overlay_mut()) {
        (HitTarget::ExtensionSetupRow(index), Some(Overlay::ExtensionSetup(flow))) => {
            let was_selected = flow.selection.selected_position() == *index;
            flow.selection.select_position(*index);
            was_selected
        }
        (HitTarget::SessionRow(index), Some(Overlay::SessionPicker(picker))) => {
            picker.list.click(*index)
        }
        (HitTarget::LoginRow(index), Some(Overlay::Login(flow))) => flow.list.click(*index),
        (HitTarget::SubtaskRow(index), Some(Overlay::Subtask(flow))) => flow.list.click(*index),
        (HitTarget::DynamicWorkflowRow(index), Some(Overlay::DynamicWorkflow(flow))) => {
            flow.list.click(*index)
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
