use rust_i18n::t;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph},
};

use crate::{
    app::state::{AppState, Overlay},
    composer, help,
    onboarding::OnboardingStatus,
    selection::Selection,
    theme::Theme,
    ui::{
        HitMap, HitTarget, KeyHint, OverlayInputMetrics, PanelSpec, PanelTone, ScreenFrame,
        ScreenRenderMetrics, ScrollZone, ScrollbarState, glyphs, register_action_bar_keys,
        render_action_bar_with_hits, render_screen_with_metrics_drag, render_scrollbar,
        render_section_box, truncate_ellipsis,
    },
};

#[derive(Clone, Copy, Debug, Default)]
pub struct OverlayRenderResult {
    pub input: Option<OverlayInputMetrics>,
    pub screen: Option<ScreenRenderMetrics>,
    pub manages_scroll_zones: bool,
}

type ChoiceHit = (usize, u16, u16, usize);
type ChoiceRender = (Vec<Line<'static>>, Vec<ChoiceHit>);

fn display_width(text: &str) -> usize {
    crate::transcript::display_width(text)
}

fn render_numbered_choices(
    labels: &[String],
    focused: Option<usize>,
    width: usize,
    theme: &Theme,
) -> ChoiceRender {
    let mut lines = Vec::new();
    let mut hits = Vec::new();
    let mut spans = Vec::new();
    let mut col = 0usize;
    let mut row = 0usize;
    for (index, label) in labels.iter().enumerate() {
        let text = format!("[{}] {}", index + 1, label);
        let token_width = display_width(&text);
        let item_width = if focused == Some(index) {
            token_width + 2
        } else {
            token_width
        };
        let needed = item_width + if col == 0 { 0 } else { 2 };
        if col > 0 && col + needed > width {
            lines.push(Line::from(spans));
            spans = Vec::new();
            col = 0;
            row += 1;
        }
        if col > 0 {
            spans.push(Span::raw("  "));
            col += 2;
        }
        let start = col as u16;
        if focused == Some(index) {
            spans.push(Span::styled(
                format!(" {text} "),
                Style::default()
                    .bg(theme.pill_active_bg)
                    .fg(theme.pill_active_fg)
                    .add_modifier(Modifier::BOLD),
            ));
            col += item_width;
        } else {
            spans.push(Span::styled(
                format!("[{}] ", index + 1),
                Style::default().fg(theme.border),
            ));
            spans.push(Span::styled(
                label.clone(),
                Style::default().fg(theme.text_muted),
            ));
            col += item_width;
        }
        let end = col.min(u16::MAX as usize) as u16;
        hits.push((row, start, end, index));
    }
    if !spans.is_empty() {
        lines.push(Line::from(spans));
    }
    (lines, hits)
}

fn register_scroll_metrics(
    hit_map: &mut HitMap,
    body_area: Rect,
    scrollbar: Option<crate::ui::ScrollbarMetrics>,
) {
    hit_map.push_scroll_zone(body_area, ScrollZone::OverlayPrimary);
    if let Some(scrollbar) = scrollbar {
        hit_map.push_scrollbar(
            crate::ui::ScrollbarZone::OverlayPrimary,
            scrollbar,
            body_area.height as usize,
        );
    }
}

fn register_choice_hits(
    hit_map: &mut HitMap,
    pinned_area: Rect,
    hits: Vec<ChoiceHit>,
    target: fn(usize) -> HitTarget,
) {
    for (row_offset, start, end, index) in hits {
        let width = end.saturating_sub(start);
        hit_map.push_target(
            Rect::new(
                pinned_area.x.saturating_add(start),
                pinned_area.y.saturating_add(row_offset as u16),
                width,
                1,
            ),
            target(index),
        );
    }
}

fn trust_body(summary: &str, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let content_width = width.saturating_sub(4).max(1);
    let mut summary_lines = Vec::new();
    for raw in summary.lines() {
        for wrapped in crate::transcript::wrap_line(raw, content_width) {
            summary_lines.push(Line::styled(wrapped, Style::default().fg(theme.text_muted)));
        }
    }
    let notice = t!("app.trust_project_notice").to_string();
    let notice_lines = crate::transcript::wrap_line(&notice, content_width)
        .into_iter()
        .map(|line| Line::styled(line, Style::default().fg(theme.warning)))
        .collect();
    let mut lines = crate::ui::box_lines(
        Some("Extension Summary"),
        None,
        summary_lines,
        width,
        false,
        crate::ui::PanelTone::Default,
        theme,
    );
    lines.push(Line::default());
    lines.extend(crate::ui::box_lines(
        Some("Security Notice"),
        None,
        notice_lines,
        width,
        false,
        crate::ui::PanelTone::Warning,
        theme,
    ));
    lines
}

fn trust_pinned(
    selection: &Selection,
    width: usize,
    theme: &Theme,
) -> ChoiceRender {
    let labels = selection
        .visible()
        .iter()
        .map(|entry| entry.1.to_string())
        .collect::<Vec<_>>();
    render_numbered_choices(&labels, selection.selected_index(), width, theme)
}

fn study_body(width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let content_width = width.saturating_sub(4).max(1);
    let explanation = rust_i18n::t!("modes.offer_title").to_string();
    let body = crate::transcript::wrap_line(&explanation, content_width)
        .into_iter()
        .map(|line| Line::styled(line, Style::default().fg(theme.text_strong)))
        .collect();
    crate::ui::box_lines(
        Some("Project Study"),
        None,
        body,
        width,
        false,
        crate::ui::PanelTone::Accent,
        theme,
    )
}

fn study_pinned(
    offer: &crate::modes::StudyOffer,
    width: usize,
    theme: &Theme,
) -> ChoiceRender {
    let labels = offer
        .selection
        .visible()
        .iter()
        .map(|entry| entry.1.to_string())
        .collect::<Vec<_>>();
    render_numbered_choices(&labels, offer.selection.selected_index(), width, theme)
}

pub fn dock_height(overlay: Option<&Overlay>, width: u16, max_height: u16, theme: &Theme) -> u16 {
    let Some(overlay) = overlay else {
        return 0;
    };
    let width = width.max(1) as usize;
    let cap = (max_height.saturating_mul(3) / 5).max(10);
    let content_lines = match overlay {
        Overlay::Approval { view, .. } => {
            crate::approval::render_scrollable_panels(view, width, theme).len()
                + crate::approval::render_pinned_choices(view, width, theme).0.len()
                + 4
        }
        Overlay::Trust {
            summary, selection, ..
        } => {
            trust_body(summary, width, theme).len()
                + trust_pinned(selection, width, theme).0.len()
                + 4
        }
        Overlay::ModelEffort(picker) => {
            crate::models::model_effort_dock_content_height(picker, width, theme)
        }
        Overlay::StudyOffer(offer) => {
            study_body(width, theme).len() + study_pinned(offer, width, theme).0.len() + 4
        }
        _ => return 0,
    };
    (content_lines as u16).min(cap).max(6)
}

pub fn draw_dock(
    frame: &mut Frame,
    state: &AppState,
    overlay: &Overlay,
    area: Rect,
    hit_map: &mut HitMap,
) -> OverlayRenderResult {
    if area.height < 4 || area.width < 12 {
        return OverlayRenderResult::default();
    }
    let width = area.width as usize;
    let mut result = OverlayRenderResult::default();
    match overlay {
        Overlay::Approval { view, scroll, .. } => {
            let mut title_left = vec![
                Span::styled(
                    "approval",
                    Style::default()
                        .fg(state.theme.warning)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(" · ", Style::default().fg(state.theme.text_faint)),
                Span::styled(
                    view.action_kind.clone(),
                    Style::default()
                        .fg(state.theme.text_strong)
                        .add_modifier(Modifier::BOLD),
                ),
            ];
            if !state.pending_approvals.is_empty() {
                title_left.push(Span::styled(
                    format!(" · 1 of {}", state.pending_approvals.len() + 1),
                    Style::default().fg(state.theme.text_muted),
                ));
            }
            let lines = crate::approval::render_scrollable_panels(view, width, &state.theme);
            let (pinned, hits) = crate::approval::render_pinned_choices(view, width, &state.theme);
                        let scrollable =
                lines.len() > area.height.saturating_sub(4 + pinned.len() as u16) as usize;
            let hints = crate::approval::action_hints(scrollable);
            let action_bar = render_action_bar_with_hits(&hints, false, width, &state.theme);
            let bottom = action_bar.line.clone();
            let metrics = crate::ui::render_dock_with_pinned(
                frame,
                area,
                title_left,
                Vec::new(),
                lines,
                pinned,
                bottom,
                *scroll,
                &state.theme,
                state.active_scrollbar_drag == Some(crate::ui::ScrollbarZone::OverlayPrimary),
            );
            register_scroll_metrics(hit_map, metrics.body_area, metrics.scrollbar);
            register_choice_hits(hit_map, metrics.pinned_area, hits, HitTarget::ApprovalChoice);
            register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);
        }
        Overlay::Trust {
            name,
            summary,
            selection,
            scroll,
            ..
        } => {
            let title_left = vec![
                Span::styled(
                    "trust",
                    Style::default()
                        .fg(state.theme.warning)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(" · ", Style::default().fg(state.theme.text_faint)),
                Span::styled(
                    name.clone(),
                    Style::default()
                        .fg(state.theme.text_strong)
                        .add_modifier(Modifier::BOLD),
                ),
            ];
            let lines = trust_body(summary, width, &state.theme);
            let (pinned, hits) = trust_pinned(selection, width, &state.theme);
            let scrollable = lines.len() > area.height.saturating_sub(4 + pinned.len() as u16) as usize;
            let mut hints = Vec::new();
            if scrollable {
                hints.push(KeyHint {
                    key: "pgup/pgdn",
                    label: "scroll",
                });
            }
            hints.extend([
                KeyHint {
                    key: "←→/↑↓",
                    label: "choose",
                },
                KeyHint {
                    key: "1-2",
                    label: "quick",
                },
                KeyHint {
                    key: "enter",
                    label: "confirm",
                },
                KeyHint {
                    key: "esc",
                    label: "deny",
                },
            ]);
            let action_bar = render_action_bar_with_hits(&hints, false, width, &state.theme);
            let bottom = action_bar.line.clone();
            let metrics = crate::ui::render_dock_with_pinned(
                frame,
                area,
                title_left,
                Vec::new(),
                lines,
                pinned,
                bottom,
                *scroll,
                &state.theme,
                state.active_scrollbar_drag == Some(crate::ui::ScrollbarZone::OverlayPrimary),
            );
            register_scroll_metrics(hit_map, metrics.body_area, metrics.scrollbar);
            register_choice_hits(hit_map, metrics.pinned_area, hits, HitTarget::TrustChoice);
            register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);
        }
        Overlay::ModelEffort(picker) => {
            let input = crate::models::render_model_effort_dock(
                frame,
                area,
                picker,
                &state.theme,
                hit_map,
                state.active_scrollbar_drag,
            )
            .map(|(row, start_col, prefix_cols)| {
                let visual_input_width = width.saturating_sub(4).max(10);
                let input = OverlayInputMetrics {
                    row,
                    start_col,
                    inner_width: visual_input_width,
                    prefix_cols,
                    masked: false,
                };
                hit_map.push_target(
                    Rect::new(start_col, row, visual_input_width as u16, 1),
                    HitTarget::InlineInput(input),
                );
                input
            });
            result.input = input;
        }
        Overlay::StudyOffer(offer) => {
            let title_left = vec![
                Span::styled(
                    "auto mode",
                    Style::default()
                        .fg(state.theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(" · ", Style::default().fg(state.theme.text_faint)),
                Span::styled("project study", Style::default().fg(state.theme.text_strong)),
            ];
            let lines = study_body(width, &state.theme);
            let (pinned, hits) = study_pinned(offer, width, &state.theme);
            let hints = [
                KeyHint {
                    key: "←→/↑↓",
                    label: "choose",
                },
                KeyHint {
                    key: "1-3",
                    label: "quick",
                },
                KeyHint {
                    key: "enter",
                    label: "confirm",
                },
                KeyHint {
                    key: "esc",
                    label: "cancel",
                },
            ];
            let action_bar = render_action_bar_with_hits(&hints, false, width, &state.theme);
            let bottom = action_bar.line.clone();
            let metrics = crate::ui::render_dock_with_pinned(
                frame,
                area,
                title_left,
                Vec::new(),
                lines,
                pinned,
                bottom,
                offer.scroll,
                &state.theme,
                state.active_scrollbar_drag == Some(crate::ui::ScrollbarZone::OverlayPrimary),
            );
            register_scroll_metrics(hit_map, metrics.body_area, metrics.scrollbar);
            register_choice_hits(hit_map, metrics.pinned_area, hits, HitTarget::StudyOfferChoice);
            register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);
        }
        _ => {}
    }
    result
}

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
    let mut screen_metrics = None;

    let mut result = match overlay {
        Overlay::Onboarding(flow) => {
            let connected_providers: Vec<&str> = state
                .providers
                .iter()
                .filter(|p| p.configured)
                .map(|p| p.id.as_str())
                .collect();
            let available_providers: Vec<&str> =
                state.providers.iter().map(|p| p.id.as_str()).collect();
            let active_model = state
                .active_session()
                .map(|s| s.model.as_str())
                .unwrap_or("no model");
            let status = OnboardingStatus {
                connected_providers,
                available_providers,
                active_model,
                thinking: state.thinking,
                permission_mode: &state.mode,
                reviewer_model: state.reviewer_model.as_deref(),
                edit_mode: &state.edit_mode,
                edit_apply_model: state.edit_apply_model.as_deref(),
                subagent_runner: &state.subagent_runner,
                subagent_general_enabled: state.subagent_general_enabled,
                acp_agents: &state.acp_agents,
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
            let input = cursor.map(|(row, start_col, prefix_cols, input_width)| OverlayInputMetrics {
                row,
                start_col,
                inner_width: input_width,
                prefix_cols,
                masked: false,
            });
            OverlayRenderResult {
                input,
                screen: Some(screen),
                manages_scroll_zones: true,
            }
        }
        Overlay::Config(surface) => {
            let input = crate::config::draw_config_screen(
                frame,
                area,
                surface,
                &state.theme,
                hit_map,
                state.active_scrollbar_drag,
            );
            OverlayRenderResult {
                input,
                screen: None,
                manages_scroll_zones: true,
            }
        }
        Overlay::Skills(view) => {
            let screen = crate::skills::draw_skills_screen(
                frame,
                area,
                view,
                &state.workspace_root,
                &state.home,
                &state.theme,
                hit_map,
            );
            OverlayRenderResult {
                input: None,
                screen: Some(screen),
                manages_scroll_zones: false,
            }
        }
        Overlay::Tree(tree_state) => {
            let rendered = crate::tree::draw_tree_screen(
                frame,
                area,
                tree_state,
                &state.theme,
                hit_map,
                state.active_scrollbar_drag == Some(crate::ui::ScrollbarZone::OverlayList),
            );
            OverlayRenderResult {
                input: rendered.input,
                screen: Some(rendered.screen),
                manages_scroll_zones: true,
            }
        }
        Overlay::ExtensionSetup(flow) => {
            let screen = crate::extension_setup::draw_extension_setup_screen(
                frame,
                area,
                flow,
                &state.theme,
                hit_map,
            );
            OverlayRenderResult {
                input: None,
                screen: Some(screen),
                manages_scroll_zones: false,
            }
        }
        Overlay::Login(flow) => {
            let rendered = crate::login::draw_login_screen(
                frame,
                area,
                flow,
                state.tick as usize,
                &state.theme,
                hit_map,
                state.active_scrollbar_drag == Some(crate::ui::ScrollbarZone::OverlayList),
            );
            OverlayRenderResult {
                input: rendered.input,
                screen: Some(rendered.screen),
                manages_scroll_zones: true,
            }
        }
        Overlay::Help { scroll } => {
            let probe = help::render(&state.keymap, inner_width, &state.theme);
            let rendered = if probe.lines.len() > body_viewport && inner_width > 1 {
                help::render(&state.keymap, inner_width - 1, &state.theme)
            } else {
                probe
            };
            let hints = help::action_hints();
            let action_bar = render_action_bar_with_hits(&hints, false, width, &state.theme);
            let bottom = action_bar.line.clone();
            let total = rendered.lines.len();
            let metrics = render_screen_with_metrics_drag(
                frame,
                area,
                ScreenFrame {
                    breadcrumbs: &["keys & commands"],
                    right_chips: Vec::new(),
                    body: rendered.lines,
                    callout: None,
                    bottom_line: bottom,
                    scroll: *scroll,
                },
                &state.theme,
                state.active_scrollbar_drag == Some(crate::ui::ScrollbarZone::OverlayPrimary),
            );
            screen_metrics = Some(metrics);
            register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);
            let viewport = metrics.body_area.height as usize;
            if viewport > 0 {
                let clamped = (*scroll).min(total.saturating_sub(viewport));
                let end = (clamped + viewport).min(total);
                for (line_index, command) in rendered.command_rows {
                    if line_index >= clamped && line_index < end {
                        hit_map.push_target(
                            ratatui::layout::Rect::new(
                                metrics.body_area.x,
                                metrics.body_area.y + (line_index - clamped) as u16,
                                metrics.body_area.width,
                                1,
                            ),
                            crate::ui::HitTarget::HelpCommand(command),
                        );
                    }
                }
            }
            OverlayRenderResult::default()
        }
        Overlay::SessionPicker(picker) => {
            let rendered = crate::sessions::draw_session_picker_screen(
                frame,
                area,
                picker,
                &state.tabs,
                &state.theme,
                hit_map,
                state.active_scrollbar_drag == Some(crate::ui::ScrollbarZone::OverlayList),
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
                state.active_scrollbar_drag == Some(crate::ui::ScrollbarZone::OverlayList),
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
                state.active_scrollbar_drag == Some(crate::ui::ScrollbarZone::OverlayPrimary),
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
            let hints = crate::context::action_hints();
            let action_bar = render_action_bar_with_hits(&hints, false, width, &state.theme);
            let bottom = action_bar.line.clone();
            let metrics = render_screen_with_metrics_drag(
                frame,
                area,
                ScreenFrame {
                    breadcrumbs: &["context"],
                    right_chips: Vec::new(),
                    body: lines,
                    callout: None,
                    bottom_line: bottom,
                    scroll: *scroll,
                },
                &state.theme,
                state.active_scrollbar_drag == Some(crate::ui::ScrollbarZone::OverlayPrimary),
            );
            screen_metrics = Some(metrics);
            register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);
            OverlayRenderResult::default()
        }
        Overlay::Diff { diff, scroll } => {
            let probe = crate::diff::render(diff, inner_width, &state.theme);
            let mut lines = if probe.len() > body_viewport && inner_width > 1 {
                crate::diff::render(diff, inner_width - 1, &state.theme)
            } else {
                probe
            };
            if lines.is_empty() {
                lines.push(Line::from(Span::styled(
                    "no diff hunks to display",
                    Style::default().fg(state.theme.text_muted),
                )));
            }
            let hints = crate::diff::action_hints();
            let action_bar = render_action_bar_with_hits(&hints, false, width, &state.theme);
            let bottom = action_bar.line.clone();
            let metrics = render_screen_with_metrics_drag(
                frame,
                area,
                ScreenFrame {
                    breadcrumbs: &["diff", &t!("diff.file_count", count = diff.files.len())],
                    right_chips: Vec::new(),
                    body: lines,
                    callout: None,
                    bottom_line: bottom,
                    scroll: *scroll,
                },
                &state.theme,
                state.active_scrollbar_drag == Some(crate::ui::ScrollbarZone::OverlayPrimary),
            );
            screen_metrics = Some(metrics);
            register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);
            OverlayRenderResult::default()
        }
        Overlay::TaskOutput { task, scroll } => {
            let probe = crate::tasks::output_lines(task, inner_width, &state.theme);
            let lines = if probe.len() > body_viewport && inner_width > 1 {
                crate::tasks::output_lines(task, inner_width - 1, &state.theme)
            } else {
                probe
            };
            let hints = [
                KeyHint {
                    key: "↑↓",
                    label: "scroll",
                },
                KeyHint {
                    key: "esc",
                    label: "close",
                },
            ];
            let action_bar = render_action_bar_with_hits(&hints, false, width, &state.theme);
            let bottom = action_bar.line.clone();
            let metrics = render_screen_with_metrics_drag(
                frame,
                area,
                ScreenFrame {
                    breadcrumbs: &["task", task.summary.task_id.as_str()],
                    right_chips: Vec::new(),
                    body: lines,
                    callout: None,
                    bottom_line: bottom,
                    scroll: *scroll,
                },
                &state.theme,
                state.active_scrollbar_drag == Some(crate::ui::ScrollbarZone::OverlayPrimary),
            );
            screen_metrics = Some(metrics);
            register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);
            OverlayRenderResult::default()
        }
        Overlay::Subtask(flow) => {
            let rendered = crate::subtask::draw_subtask_screen(
                frame,
                area,
                flow,
                &state.theme,
                hit_map,
                state.active_scrollbar_drag == Some(crate::ui::ScrollbarZone::OverlayList),
            );
            OverlayRenderResult {
                input: rendered.input,
                screen: Some(rendered.screen),
                manages_scroll_zones: true,
            }
        }
        Overlay::Workflow(flow) => {
            let rendered = crate::workflows::draw_workflow_screen(
                frame,
                area,
                flow,
                &state.theme,
                hit_map,
                state.active_scrollbar_drag == Some(crate::ui::ScrollbarZone::OverlayList),
            );
            OverlayRenderResult {
                input: rendered.input,
                screen: Some(rendered.screen),
                manages_scroll_zones: true,
            }
        }
        Overlay::Research(flow) => {
            let rendered = crate::research::draw_research_screen(
                frame,
                area,
                flow,
                &state.theme,
                hit_map,
                state.active_scrollbar_drag == Some(crate::ui::ScrollbarZone::OverlayList),
            );
            OverlayRenderResult {
                input: rendered.input,
                screen: Some(rendered.screen),
                manages_scroll_zones: true,
            }
        }
        _ => OverlayRenderResult::default(),
    };
    if let Some(screen) = screen_metrics {
        result.screen = Some(screen);
    }
    result
}

pub fn draw_menu(
    frame: &mut Frame,
    menu: &composer::Menu,
    composer_area: Rect,
    state: &AppState,
    hit_map: &mut HitMap,
) {
    let total = menu.selection.len();
    if total == 0 {
        return;
    }
    let available_rows = composer_area.y.saturating_sub(3) as usize;
    let max_rows = available_rows.min(8);
    if max_rows == 0 {
        return;
    }
    let (start, window) = match menu.scroll_offset {
        Some(offset) => menu.selection.window_at(max_rows, offset),
        None => menu.selection.window(max_rows),
    };
    if window.is_empty() {
        return;
    }
    let width = composer_area.width.min(if menu.kind == composer::MenuKind::Commands { 76 } else { 64 });
    if width < 4 {
        return;
    }
    let height = window.len() as u16 + 3;
    if composer_area.y < height {
        return;
    }
    let area = Rect::new(
        composer_area.x,
        composer_area.y - height,
        width,
        height,
    );
    let title_key = match menu.kind {
        composer::MenuKind::Commands => composer::strings::COMMANDS_TITLE,
        composer::MenuKind::Files => composer::strings::FILES_TITLE,
    };
    let title = rust_i18n::t!(title_key).to_string();
    let overflows = total > window.len();
    frame.render_widget(Clear, area);
    let (content, scrollbar_area) = render_section_box(
        frame,
        area,
        &PanelSpec {
            title: Some(&title),
            badge: None,
            focused: true,
            tone: PanelTone::Default,
            fill_bg: Some(state.theme.surface_raised),
        },
        overflows,
        &state.theme,
    );
    if content.width == 0 || content.height == 0 {
        return;
    }

    let focused = menu.selection.selected_position();
    let text_width = content.width.saturating_sub(2) as usize;
    let lines: Vec<Line<'static>> = window
        .iter()
        .enumerate()
        .map(|(offset, (_, label))| {
            let absolute = start + offset;
            let is_focused = absolute == focused;
            let marker = if is_focused {
                glyphs::FOCUS_GUTTER
            } else {
                glyphs::EMPTY_GUTTER
            };
            let marker_style = if is_focused {
                Style::default()
                    .fg(state.theme.accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(state.theme.text)
            };
            let label_style = if is_focused {
                Style::default()
                    .fg(state.theme.text_strong)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(state.theme.text)
            };
            let mut spans = vec![Span::styled(marker, marker_style)];
            if menu.kind == composer::MenuKind::Commands && content.width >= 52 {
                let label_width = 24usize;
                let fitted_label = truncate_ellipsis(label, label_width);
                let label_columns = display_width(&fitted_label);
                spans.push(Span::styled(fitted_label, label_style));
                spans.push(Span::raw(" ".repeat(label_width.saturating_sub(label_columns) + 2)));
                if let Some(description) = command_completion_description(label) {
                    let remaining = text_width.saturating_sub(label_width + 2);
                    spans.push(Span::styled(
                        truncate_ellipsis(&description, remaining),
                        Style::default().fg(state.theme.text_faint),
                    ));
                }
            } else {
                spans.push(Span::styled(truncate_ellipsis(label, text_width), label_style));
            }
            if is_focused && state.theme.row_focus_bg != Color::Reset {
                for span in &mut spans {
                    span.style = span.style.bg(state.theme.row_focus_bg);
                }
            }
            Line::from(spans)
        })
        .collect();
    let rows_area = Rect::new(content.x, content.y, content.width, content.height.saturating_sub(1));
    frame.render_widget(Paragraph::new(lines), rows_area);
    let hint = rust_i18n::t!("menu.completion_hint").to_string();
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            format!("{}{}", glyphs::EMPTY_GUTTER, hint),
            Style::default().fg(state.theme.text_faint),
        ))),
        Rect::new(content.x, content.bottom().saturating_sub(1), content.width, 1),
    );

    hit_map.push_scroll_zone(area, ScrollZone::CompletionMenu);
    for row in 0..window.len() {
        hit_map.push_target(
            Rect::new(
                content.x,
                content.y.saturating_add(row.min(u16::MAX as usize) as u16),
                content.width,
                1,
            ),
            HitTarget::CompletionItem(start + row),
        );
    }
    if overflows && let Some(scrollbar_area) = scrollbar_area {
        let metrics = render_scrollbar(
            frame,
            scrollbar_area,
            ScrollbarState {
                total_items: total,
                viewport_items: window.len(),
                offset: start,
            },
            &state.theme,
            state.active_scrollbar_drag == Some(crate::ui::ScrollbarZone::CompletionMenu),
        );
        if let Some(metrics) = metrics {
            hit_map.push_scrollbar(
                crate::ui::ScrollbarZone::CompletionMenu,
                metrics,
                window.len(),
            );
        }
    }
}

fn command_completion_description(label: &str) -> Option<String> {
    let name = label.strip_prefix('/')?.split_whitespace().next()?;
    crate::commands::find(name).map(|command| rust_i18n::t!(command.description_key).to_string())
}

pub fn selection_lines(selection: &Selection, theme: &Theme) -> Vec<Line<'static>> {
    selection_lines_windowed(selection, selection.len().max(1), theme)
}

pub fn selection_lines_windowed(
    selection: &Selection,
    max_rows: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let focused = selection.selected_position();
    let (start, slice) = selection.window(max_rows);
    let total = selection.len();
    let mut lines: Vec<Line<'static>> = slice
        .into_iter()
        .enumerate()
        .map(|(offset, (_, label))| {
            let absolute = start + offset;
            let is_focused = absolute == focused;
            let marker = if is_focused {
                glyphs::FOCUS_GUTTER
            } else {
                glyphs::EMPTY_GUTTER
            };
            let marker_style = if is_focused {
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.text)
            };
            let label_style = if is_focused {
                Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.text)
            };
            Line::from(vec![
                Span::styled(marker, marker_style),
                Span::styled(label.to_owned(), label_style),
            ])
        })
        .collect();
    if total > max_rows && max_rows > 0 {
        let end = (start + max_rows).min(total);
        lines.push(Line::from(Span::styled(
            format!("  showing {}-{end} of {total}", start + 1),
            Style::default().fg(theme.text_faint),
        )));
    }
    lines
}
