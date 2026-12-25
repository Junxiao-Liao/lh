use ratatui::{Frame, layout::Rect};

use super::{OverlayRenderResult, text_screen};
use crate::{
    app::state::{AppState, Overlay},
    ui::{HitMap, OverlayInputMetrics, ScrollbarZone},
};

pub(crate) fn draw_screen(
    frame: &mut Frame<'_>,
    state: &AppState,
    overlay: &Overlay,
    area: Rect,
    hit_map: &mut HitMap,
) -> OverlayRenderResult {
    match overlay {
        Overlay::Onboarding(flow) => OverlayRenderResult {
            input: None,
            screen: Some(crate::onboarding::draw_onboarding_screen(
                frame,
                area,
                flow,
                &state.setup_values(),
                &state.theme,
                hit_map,
            )),
            manages_scroll_zones: false,
        },
        Overlay::ModelEffort(picker) => OverlayRenderResult {
            input: super::draw_model_dock(frame, state, picker, area, hit_map),
            screen: None,
            manages_scroll_zones: true,
        },
        Overlay::Config(surface) => OverlayRenderResult {
            input: crate::config::draw_config_screen(
                frame,
                area,
                surface,
                &state.theme,
                hit_map,
                state.active_scrollbar_drag,
            ),
            screen: None,
            manages_scroll_zones: true,
        },
        Overlay::ExtensionSetup(flow) => OverlayRenderResult {
            input: None,
            screen: Some(crate::extension_setup::draw_extension_setup_screen(
                frame,
                area,
                flow,
                &state.theme,
                hit_map,
            )),
            manages_scroll_zones: false,
        },
        Overlay::Help { scroll } => text_screen::draw_help(frame, state, *scroll, area, hit_map),
        Overlay::Context { .. } => text_screen::draw_context(frame, state, overlay, area, hit_map),
        Overlay::TaskOutput { task, scroll } => {
            text_screen::draw_task_output(frame, state, task, *scroll, area, hit_map)
        }
        Overlay::Btw(btw) => text_screen::draw_btw(frame, state, btw, area, hit_map),
        other => draw_managed_screen(frame, state, other, area, hit_map),
    }
}

fn draw_managed_screen(
    frame: &mut Frame<'_>,
    state: &AppState,
    overlay: &Overlay,
    area: Rect,
    hit_map: &mut HitMap,
) -> OverlayRenderResult {
    let list_dragging = state.active_scrollbar_drag == Some(ScrollbarZone::OverlayList);
    match overlay {
        Overlay::Tree(tree_state) => {
            let rendered = crate::tree::draw_tree_screen(
                frame,
                area,
                tree_state,
                &state.theme,
                hit_map,
                list_dragging,
            );
            managed_result(rendered.input, rendered.screen)
        }
        Overlay::Login(flow) => {
            let rendered = crate::login::draw_login_screen(
                frame,
                area,
                &crate::login::LoginDrawSpec {
                    flow,
                    tick: state.tick as usize,
                    dragging: list_dragging,
                },
                &state.theme,
                hit_map,
            );
            managed_result(rendered.input, rendered.screen)
        }
        Overlay::Skills(view) => {
            let rendered = crate::skills::draw_skills_screen(
                frame,
                area,
                &crate::skills::SkillsDrawSpec {
                    view,
                    workspace_root: &state.workspace_root,
                    home: &state.home,
                    dragging: list_dragging,
                },
                &state.theme,
                hit_map,
            );
            managed_result(rendered.input, rendered.screen)
        }
        Overlay::SessionPicker(picker) => {
            let rendered = crate::sessions::draw_session_picker_screen(
                frame,
                area,
                &crate::sessions::SessionPickerDrawSpec {
                    picker,
                    active_id: state.root_session_id(),
                    dragging: list_dragging,
                },
                &state.theme,
                hit_map,
            );
            managed_result(rendered.input, rendered.screen)
        }
        Overlay::Plan(editor) => {
            let rendered = crate::plans::draw_plan_screen(
                frame,
                area,
                editor,
                &state.theme,
                hit_map,
                list_dragging,
            );
            managed_result(rendered.input, rendered.screen)
        }
        Overlay::Subtask(_) | Overlay::DynamicWorkflow(_) | Overlay::DeepResearch(_) => {
            draw_workflow_screen(frame, state, overlay, area, hit_map)
        }
        _ => OverlayRenderResult::default(),
    }
}

fn draw_workflow_screen(
    frame: &mut Frame<'_>,
    state: &AppState,
    overlay: &Overlay,
    area: Rect,
    hit_map: &mut HitMap,
) -> OverlayRenderResult {
    let list_dragging = state.active_scrollbar_drag == Some(ScrollbarZone::OverlayList);
    match overlay {
        Overlay::Subtask(flow) => {
            let rendered = crate::subtask::draw_subtask_screen(
                frame,
                area,
                flow,
                &state.theme,
                hit_map,
                list_dragging,
            );
            managed_result(rendered.input, rendered.screen)
        }
        Overlay::DynamicWorkflow(flow) => {
            let rendered = crate::dynamic_workflows::draw_dynamic_workflow_screen(
                frame,
                area,
                &crate::dynamic_workflows::DynamicWorkflowDrawSpec {
                    flow,
                    workspace_root: &state.workspace_root,
                    home: &state.home,
                    dragging: list_dragging,
                },
                &state.theme,
                hit_map,
            );
            managed_result(rendered.input, rendered.screen)
        }
        Overlay::DeepResearch(flow) => {
            let rendered = crate::deep_research::draw_deep_research_screen(
                frame,
                area,
                flow,
                &state.theme,
                hit_map,
                list_dragging,
            );
            managed_result(rendered.input, rendered.screen)
        }
        _ => OverlayRenderResult::default(),
    }
}

fn managed_result(
    input: Option<OverlayInputMetrics>,
    screen: crate::ui::ScreenRenderMetrics,
) -> OverlayRenderResult {
    OverlayRenderResult {
        input,
        screen: Some(screen),
        manages_scroll_zones: true,
    }
}
