use ratatui::{Frame, layout::Rect};
use rust_i18n::t;

use super::{OverlayRenderResult, key_hints};
use crate::{
    app::state::{AppState, Overlay},
    help,
    onboarding::OnboardingStatus,
    ui::{
        HitMap, KeyHint, OverlayInputMetrics, ScreenFrame, ScrollbarZone, register_action_bar_keys,
        render_action_bar_with_hits, render_screen_with_metrics_drag_hits,
    },
};

pub(crate) fn draw_screen(
    frame: &mut Frame<'_>,
    state: &AppState,
    overlay: &Overlay,
    area: Rect,
    hit_map: &mut HitMap,
) -> OverlayRenderResult {
    match overlay {
        Overlay::Onboarding(flow) => draw_onboarding_overlay(frame, state, flow, area, hit_map),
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
        Overlay::Skills(view) => OverlayRenderResult {
            input: None,
            screen: Some(crate::skills::draw_skills_screen(
                frame,
                area,
                view,
                (&state.workspace_root, &state.home),
                &state.theme,
                hit_map,
            )),
            manages_scroll_zones: false,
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
        Overlay::Help { scroll } => draw_help_overlay(frame, state, *scroll, area, hit_map),
        Overlay::Context {
            report,
            totals,
            scroll,
        } => draw_context_overlay(
            frame,
            state,
            report,
            totals.as_ref(),
            *scroll,
            area,
            hit_map,
        ),
        Overlay::TaskOutput { task, scroll } => {
            draw_task_output_overlay(frame, state, task, *scroll, area, hit_map)
        }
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
    let primary_dragging = state.active_scrollbar_drag == Some(ScrollbarZone::OverlayPrimary);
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
        Overlay::Btw(overlay) => {
            let rendered = crate::btw::draw_btw_screen(
                frame,
                area,
                &crate::btw::BtwDrawSpec {
                    overlay,
                    tick: state.tick as usize,
                    dragging: primary_dragging,
                },
                &state.theme,
                hit_map,
            );
            managed_result(None, rendered.screen)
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
                flow,
                &state.theme,
                hit_map,
                list_dragging,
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

fn draw_help_overlay(
    frame: &mut Frame<'_>,
    state: &AppState,
    scroll: usize,
    area: Rect,
    hit_map: &mut HitMap,
) -> OverlayRenderResult {
    let width = area.width as usize;
    let inner_width = width.saturating_sub(2).max(20);
    let body_viewport = usize::from(area.height.saturating_sub(4));
    let primary_dragging = state.active_scrollbar_drag == Some(ScrollbarZone::OverlayPrimary);
    let probe = help::render(inner_width, &state.theme);
    let rendered = if probe.lines.len() > body_viewport && inner_width > 1 {
        help::render(inner_width - 1, &state.theme)
    } else {
        probe
    };
    let hint_pairs = help::action_hints();
    let hints = key_hints(&hint_pairs);
    let action_bar = render_action_bar_with_hits(&hints, width, &state.theme);
    let metrics = render_screen_with_metrics_drag_hits(
        frame,
        area,
        ScreenFrame {
            breadcrumbs: &[t!("help.breadcrumb").as_ref()],
            right_chips: Vec::new(),
            body: rendered.lines,
            callout: None,
            bottom_line: action_bar.line.clone(),
            scroll,
        },
        &state.theme,
        primary_dragging,
        hit_map,
    );
    register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);
    OverlayRenderResult {
        input: None,
        screen: Some(metrics),
        manages_scroll_zones: false,
    }
}

fn draw_onboarding_overlay(
    frame: &mut Frame<'_>,
    state: &AppState,
    flow: &crate::onboarding::OnboardingFlow,
    area: Rect,
    hit_map: &mut HitMap,
) -> OverlayRenderResult {
    let connected_providers: Vec<&str> = state
        .providers
        .iter()
        .filter(|p| p.configured)
        .map(|p| p.id.as_str())
        .collect();
    let available_providers: Vec<&str> = state.providers.iter().map(|p| p.id.as_str()).collect();
    let no_model = t!("app.no_model").to_string();
    let active_model = state
        .active_session()
        .map_or(no_model.as_str(), |s| s.model.as_str());
    let status = OnboardingStatus {
        connected_providers,
        available_providers,
        active_model,
        thinking: state.thinking,
        permission_mode: &state.mode,
        reviewer_model: state.reviewer_model.as_deref(),
        edit_mode: &state.edit_mode,
        edit_apply_model: state.edit_apply_model.as_deref(),
        subagent_general_enabled: state.subagent_general_enabled,
        extensions: &state.extensions,
    };
    let (cursor, screen) = crate::onboarding::draw_onboarding_screen(
        frame,
        area,
        &crate::onboarding::OnboardingDrawSpec {
            flow,
            status: &status,
            dragging_scrollbar: state.active_scrollbar_drag,
        },
        &state.theme,
        hit_map,
    );
    let input = cursor.map(
        |(row, start_col, prefix_cols, input_width)| OverlayInputMetrics {
            row,
            start_col,
            inner_width: input_width,
            prefix_cols,
            masked: false,
        },
    );
    OverlayRenderResult {
        input,
        screen: Some(screen),
        manages_scroll_zones: true,
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal helper rendering context overlay"
)]
fn draw_context_overlay(
    frame: &mut Frame<'_>,
    state: &AppState,
    report: &lh_core::api::session::ContextReport,
    totals: Option<&lh_core::api::session::UsageTotals>,
    scroll: usize,
    area: Rect,
    hit_map: &mut HitMap,
) -> OverlayRenderResult {
    let width = area.width as usize;
    let inner_width = width.saturating_sub(2).max(20);
    let body_viewport = usize::from(area.height.saturating_sub(4));
    let primary_dragging = state.active_scrollbar_drag == Some(ScrollbarZone::OverlayPrimary);
    let probe = crate::context::render_with_totals(report, totals, inner_width, &state.theme);
    let lines = if probe.len() > body_viewport && inner_width > 1 {
        crate::context::render_with_totals(report, totals, inner_width - 1, &state.theme)
    } else {
        probe
    };
    let hint_pairs = crate::context::action_hints();
    let hints = key_hints(&hint_pairs);
    let action_bar = render_action_bar_with_hits(&hints, width, &state.theme);
    let metrics = render_screen_with_metrics_drag_hits(
        frame,
        area,
        ScreenFrame {
            breadcrumbs: &[t!("context.breadcrumb").as_ref()],
            right_chips: Vec::new(),
            body: lines,
            callout: None,
            bottom_line: action_bar.line.clone(),
            scroll,
        },
        &state.theme,
        primary_dragging,
        hit_map,
    );
    register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);
    OverlayRenderResult {
        input: None,
        screen: Some(metrics),
        manages_scroll_zones: false,
    }
}

fn draw_task_output_overlay(
    frame: &mut Frame<'_>,
    state: &AppState,
    task: &crate::tasks::TaskOutput,
    scroll: usize,
    area: Rect,
    hit_map: &mut HitMap,
) -> OverlayRenderResult {
    let width = area.width as usize;
    let inner_width = width.saturating_sub(2).max(20);
    let body_viewport = usize::from(area.height.saturating_sub(4));
    let primary_dragging = state.active_scrollbar_drag == Some(ScrollbarZone::OverlayPrimary);
    let probe = crate::tasks::output_lines(task, inner_width, &state.theme);
    let lines = if probe.len() > body_viewport && inner_width > 1 {
        crate::tasks::output_lines(task, inner_width - 1, &state.theme)
    } else {
        probe
    };
    let scroll_label = t!("tasks.hint_scroll").to_string();
    let close_label = t!("tasks.hint_close").to_string();
    let hints = [
        KeyHint {
            key: "↑↓",
            label: &scroll_label,
        },
        KeyHint {
            key: "esc",
            label: &close_label,
        },
    ];
    let action_bar = render_action_bar_with_hits(&hints, width, &state.theme);
    let metrics = render_screen_with_metrics_drag_hits(
        frame,
        area,
        ScreenFrame {
            breadcrumbs: &[
                t!("tasks.breadcrumb").as_ref(),
                task.summary.task_id.as_str(),
            ],
            right_chips: Vec::new(),
            body: lines,
            callout: None,
            bottom_line: action_bar.line.clone(),
            scroll,
        },
        &state.theme,
        primary_dragging,
        hit_map,
    );
    register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);
    OverlayRenderResult {
        input: None,
        screen: Some(metrics),
        manages_scroll_zones: false,
    }
}
