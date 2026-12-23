use crate::{
    app::{
        effect::Effect,
        state::{AppState, Overlay},
    },
    onboarding::OnboardingStep,
    terminal::MouseAction,
};

pub(crate) fn handle_overlay_mouse(state: &mut AppState, action: MouseAction) -> Vec<Effect> {
    let step = 3usize;
    match (state.active_overlay_mut(), action) {
        (Some(Overlay::Help { scroll }), MouseAction::ScrollUp)
        | (Some(Overlay::Context { scroll, .. }), MouseAction::ScrollUp)
        | (Some(Overlay::TaskOutput { scroll, .. }), MouseAction::ScrollUp)
        | (Some(Overlay::Approval { scroll, .. }), MouseAction::ScrollUp)
        | (Some(Overlay::Trust { scroll, .. }), MouseAction::ScrollUp) => {
            *scroll = scroll.saturating_sub(step);
        }
        (Some(Overlay::Help { scroll }), MouseAction::ScrollDown)
        | (Some(Overlay::Context { scroll, .. }), MouseAction::ScrollDown)
        | (Some(Overlay::TaskOutput { scroll, .. }), MouseAction::ScrollDown)
        | (Some(Overlay::Approval { scroll, .. }), MouseAction::ScrollDown)
        | (Some(Overlay::Trust { scroll, .. }), MouseAction::ScrollDown) => {
            *scroll = scroll.saturating_add(step);
        }
        (Some(Overlay::Question { view, .. }), MouseAction::ScrollUp) => view.scroll_up(step),
        (Some(Overlay::Question { view, .. }), MouseAction::ScrollDown) => view.scroll_down(step),
        (Some(Overlay::Btw(overlay)), MouseAction::ScrollUp) => {
            overlay.scroll = overlay.scroll.saturating_sub(step);
        }
        (Some(Overlay::Btw(overlay)), MouseAction::ScrollDown) => {
            overlay.scroll = overlay.scroll.saturating_add(step);
        }
        _ => {}
    }
    Vec::new()
}

pub(crate) fn clamp_overlay_primary_scroll(
    state: &mut AppState,
    effective_offset: usize,
    max_offset: usize,
) {
    match state.active_overlay_mut() {
        Some(Overlay::Help { scroll })
        | Some(Overlay::Context { scroll, .. })
        | Some(Overlay::TaskOutput { scroll, .. })
        | Some(Overlay::Approval { scroll, .. })
        | Some(Overlay::Trust { scroll, .. }) => *scroll = (*scroll).min(max_offset),
        Some(Overlay::Question { view, .. }) => view.clamp_scroll(effective_offset, max_offset),
        Some(Overlay::Btw(overlay)) => overlay.scroll = overlay.scroll.min(max_offset),
        Some(Overlay::Onboarding(flow)) => flow.scroll = flow.scroll.min(max_offset),
        Some(Overlay::Skills(view)) => view.clamp_scroll(max_offset),
        _ => {}
    }
}

pub(crate) fn set_overlay_primary_scroll(state: &mut AppState, offset: usize) {
    match state.active_overlay_mut() {
        Some(Overlay::Help { scroll })
        | Some(Overlay::Context { scroll, .. })
        | Some(Overlay::TaskOutput { scroll, .. })
        | Some(Overlay::Approval { scroll, .. })
        | Some(Overlay::Trust { scroll, .. }) => *scroll = offset,
        Some(Overlay::Question { view, .. }) => view.set_scroll(offset),
        Some(Overlay::Btw(overlay)) => overlay.scroll = offset,
        Some(Overlay::Onboarding(flow)) => flow.scroll = offset,
        Some(Overlay::Skills(view)) => view.set_scroll(offset),
        _ => {}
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
