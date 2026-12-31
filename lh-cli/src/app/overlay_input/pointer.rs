use crate::app::state::{AppState, Overlay};

pub(crate) fn clamp_overlay_primary_scroll(
    state: &mut AppState,
    effective_offset: usize,
    max_offset: usize,
) {
    match state.active_overlay_mut() {
        Some(
            Overlay::Help { scroll }
            | Overlay::Context { scroll, .. }
            | Overlay::TaskOutput { scroll, .. }
            | Overlay::DynamicWorkflowText { scroll, .. },
        ) => scroll.set_end(max_offset),
        Some(Overlay::Btw(overlay)) => overlay.scroll.set_end(max_offset),
        Some(_) => {}
        None => state
            .user_requests
            .clamp_scroll(effective_offset, max_offset),
    }
}

pub(crate) fn set_overlay_primary_scroll(state: &mut AppState, offset: usize) {
    match state.active_overlay_mut() {
        Some(
            Overlay::Help { scroll }
            | Overlay::Context { scroll, .. }
            | Overlay::TaskOutput { scroll, .. }
            | Overlay::DynamicWorkflowText { scroll, .. },
        ) => scroll.scroll_to(offset),
        Some(Overlay::Btw(overlay)) => overlay.scroll.scroll_to(offset),
        Some(_) => {}
        None => state.user_requests.set_scroll(offset),
    }
}

pub(crate) fn set_overlay_list_scroll(state: &mut AppState, offset: usize) {
    match state.active_overlay_mut() {
        Some(Overlay::Tree(tree)) => tree.set_scroll(offset),
        Some(Overlay::Plan(editor)) => editor.set_scroll(offset),
        Some(Overlay::SessionPicker(picker)) => picker.list.scroll_offset = Some(offset),
        Some(Overlay::Login(flow)) => flow.list.scroll_offset = Some(offset),
        Some(Overlay::Skills(view)) => view.list.scroll_offset = Some(offset),
        Some(Overlay::Subtask(flow)) => flow.list.scroll_offset = Some(offset),
        Some(Overlay::DynamicWorkflow(flow)) => flow.set_scroll(offset),
        Some(Overlay::ModelEffort(picker)) => picker.set_list_scroll(offset),
        _ => {}
    }
}
