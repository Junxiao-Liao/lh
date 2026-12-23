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

pub fn draw_screen(
    frame: &mut Frame,
    state: &AppState,
    overlay: &Overlay,
    area: Rect,
    hit_map: &mut HitMap,
) -> OverlayRenderResult {
    let width = area.width as usize;
    let inner_width = width.saturating_sub(2).max(20);
    let body_viewport = usize::from(area.height.saturating_sub(4));
    let list_dragging = state.active_scrollbar_drag == Some(ScrollbarZone::OverlayList);
    let primary_dragging = state.active_scrollbar_drag == Some(ScrollbarZone::OverlayPrimary);

    match overlay {
        Overlay::Onboarding(flow) => {
            let connected_providers: Vec<&str> = state
                .providers
                .iter()
                .filter(|p| p.configured)
                .map(|p| p.id.as_str())
                .collect();
            let available_providers: Vec<&str> =
                state.providers.iter().map(|p| p.id.as_str()).collect();
            let no_model = t!("app.no_model").to_string();
            let active_model = state
                .active_session()
                .map(|s| s.model.as_str())
                .unwrap_or(no_model.as_str());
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
                flow,
                &status,
                &state.theme,
                hit_map,
                state.active_scrollbar_drag,
            );
            let input =
                cursor.map(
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
                &state.workspace_root,
                &state.home,
                &state.theme,
                hit_map,
            )),
            manages_scroll_zones: false,
        },
        Overlay::Tree(tree_state) => {
            let rendered = crate::tree::draw_tree_screen(
                frame,
                area,
                tree_state,
                &state.theme,
                hit_map,
                list_dragging,
            );
            OverlayRenderResult {
                input: rendered.input,
                screen: Some(rendered.screen),
                manages_scroll_zones: true,
            }
        }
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
        Overlay::Login(flow) => {
            let rendered = crate::login::draw_login_screen(
                frame,
                area,
                flow,
                state.tick as usize,
                &state.theme,
                hit_map,
                list_dragging,
            );
            OverlayRenderResult {
                input: rendered.input,
                screen: Some(rendered.screen),
                manages_scroll_zones: true,
            }
        }
        Overlay::Help { scroll } => {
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
                    scroll: *scroll,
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
        Overlay::SessionPicker(picker) => {
            let rendered = crate::sessions::draw_session_picker_screen(
                frame,
                area,
                picker,
                state.root_session_id(),
                &state.theme,
                hit_map,
                list_dragging,
            );
            OverlayRenderResult {
                input: rendered.input,
                screen: Some(rendered.screen),
                manages_scroll_zones: true,
            }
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
            OverlayRenderResult {
                input: rendered.input,
                screen: Some(rendered.screen),
                manages_scroll_zones: true,
            }
        }
        Overlay::Btw(overlay) => {
            let rendered = crate::btw::draw_btw_screen(
                frame,
                area,
                overlay,
                state.tick as usize,
                &state.theme,
                hit_map,
                primary_dragging,
            );
            OverlayRenderResult {
                input: None,
                screen: Some(rendered.screen),
                manages_scroll_zones: true,
            }
        }
        Overlay::Context {
            report,
            totals,
            scroll,
        } => {
            let probe = crate::context::render_with_totals(
                report,
                totals.as_ref(),
                inner_width,
                &state.theme,
            );
            let lines = if probe.len() > body_viewport && inner_width > 1 {
                crate::context::render_with_totals(
                    report,
                    totals.as_ref(),
                    inner_width - 1,
                    &state.theme,
                )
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
                    scroll: *scroll,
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
        Overlay::TaskOutput { task, scroll } => {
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
                    scroll: *scroll,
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
        Overlay::Subtask(flow) => {
            let rendered = crate::subtask::draw_subtask_screen(
                frame,
                area,
                flow,
                &state.theme,
                hit_map,
                list_dragging,
            );
            OverlayRenderResult {
                input: rendered.input,
                screen: Some(rendered.screen),
                manages_scroll_zones: true,
            }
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
            OverlayRenderResult {
                input: rendered.input,
                screen: Some(rendered.screen),
                manages_scroll_zones: true,
            }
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
            OverlayRenderResult {
                input: rendered.input,
                screen: Some(rendered.screen),
                manages_scroll_zones: true,
            }
        }
        _ => OverlayRenderResult::default(),
    }
}
