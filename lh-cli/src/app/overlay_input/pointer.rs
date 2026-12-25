use crate::{
    app::state::{AppState, Overlay},
    onboarding::OnboardingStep,
};

pub(crate) fn clamp_overlay_primary_scroll(
    state: &mut AppState,
    effective_offset: usize,
    max_offset: usize,
) {
    match state.active_overlay_mut() {
        Some(Overlay::Help { scroll })
        | Some(Overlay::Context { scroll, .. })
        | Some(Overlay::TaskOutput { scroll, .. }) => *scroll = (*scroll).min(max_offset),
        Some(Overlay::Btw(overlay)) => overlay.scroll = overlay.scroll.min(max_offset),
        Some(Overlay::Onboarding(flow)) => flow.scroll = flow.scroll.min(max_offset),
        Some(Overlay::Skills(view)) => view.clamp_scroll(max_offset),
        Some(_) => {}
        None => state
            .user_requests
            .clamp_scroll(effective_offset, max_offset),
    }
}

pub(crate) fn set_overlay_primary_scroll(state: &mut AppState, offset: usize) {
    match state.active_overlay_mut() {
        Some(Overlay::Help { scroll })
        | Some(Overlay::Context { scroll, .. })
        | Some(Overlay::TaskOutput { scroll, .. }) => *scroll = offset,
        Some(Overlay::Btw(overlay)) => overlay.scroll = offset,
        Some(Overlay::Onboarding(flow)) => flow.scroll = offset,
        Some(Overlay::Skills(view)) => view.set_scroll(offset),
        Some(_) => {}
        None => state.user_requests.set_scroll(offset),
    }
}

pub(crate) fn set_overlay_list_scroll(state: &mut AppState, offset: usize) {
    match state.active_overlay_mut() {
        Some(Overlay::Tree(tree)) => tree.set_scroll(offset),
        Some(Overlay::Plan(editor)) => editor.set_scroll(offset),
        Some(Overlay::SessionPicker(picker)) => picker.set_scroll(offset),
        Some(Overlay::Login(flow)) => flow.set_scroll(offset),
        Some(Overlay::Subtask(flow)) => flow.set_scroll(offset),
        Some(Overlay::DynamicWorkflow(flow)) => flow.set_scroll(offset),
        Some(Overlay::DeepResearch(flow)) => flow.set_scroll(offset),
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
