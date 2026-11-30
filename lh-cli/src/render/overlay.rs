use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Clear, Paragraph},
};

use crate::{
    app::state::{AppState, Overlay},
    composer, help,
    onboarding::OnboardingStatus,
    selection::Selection,
    theme::Theme,
    ui::{
        Callout, CalloutTone, KeyHint, OverlayInputMetrics, ScreenFrame, glyphs, render_action_bar,
        render_dock_with_metrics, render_screen_with_metrics, HitMap, HitTarget, ScrollZone, ScreenRenderMetrics,
    },
};

#[derive(Clone, Copy, Debug, Default)]
pub struct OverlayRenderResult {
    pub input: Option<OverlayInputMetrics>,
    pub screen: Option<ScreenRenderMetrics>,
}

pub fn dock_height(overlay: Option<&Overlay>, width: u16, max_height: u16) -> u16 {
    let Some(overlay) = overlay else {
        return 0;
    };
    let inner_width = width.saturating_sub(2).max(20) as usize;
    let cap = (max_height.saturating_mul(2) / 5).max(8);
    let content_lines = match overlay {
        Overlay::Approval { view, .. } => {
            crate::approval::render(view, inner_width, &crate::theme::default_theme()).len() + 3
        }
        Overlay::Trust {
            summary, selection, ..
        } => summary.lines().count() + selection.len() + 5,
        Overlay::ModelEffort(picker) => {
            let list_rows = if picker.loading {
                3
            } else {
                picker.selection.len().clamp(3, 8)
            };
            list_rows + 8
        }
        Overlay::StudyOffer(_) => 9,
        _ => return 0,
    };
    (content_lines as u16).min(cap).max(6)
}

pub fn draw_dock(
    frame: &mut Frame,
    state: &AppState,
    overlay: &Overlay,
    area: Rect,
) -> OverlayRenderResult {
    if area.height < 4 || area.width < 12 {
        return OverlayRenderResult::default();
    }
    let width = area.width as usize;
    let inner_width = width.saturating_sub(2).max(16);
    let inner_height = area.height.saturating_sub(4) as usize;
    let mut screen_metrics = None;
    let mut result = match overlay {
        Overlay::Approval { view, scroll, .. } => {
            let title_left = vec![Span::styled(
                format!(" {} ", view.title),
                Style::default()
                    .fg(state.theme.warning)
                    .add_modifier(Modifier::BOLD),
            )];
            let lines = crate::approval::render(view, inner_width, &state.theme);
            let hints = crate::approval::action_hints();
            let bottom = render_action_bar(&hints, false, width, &state.theme);
            screen_metrics = Some(render_dock_with_metrics(
                frame,
                area,
                title_left,
                Vec::new(),
                lines,
                None,
                bottom,
                *scroll,
                &state.theme,
            ));
            OverlayRenderResult::default()
        }
        Overlay::Trust {
            name,
            summary,
            selection,
            scroll,
            ..
        } => {
            let title = rust_i18n::t!("app.trust_title", name = name.as_str()).to_string();
            let title_left = vec![Span::styled(
                format!(" {title}"),
                Style::default()
                    .fg(state.theme.warning)
                    .add_modifier(Modifier::BOLD),
            )];
            let mut lines = Vec::new();
            for raw in summary.lines() {
                for wrapped in crate::transcript::wrap_line(raw, inner_width.saturating_sub(2).max(12))
                {
                    lines.push(Line::from(vec![
                        Span::styled(
                            glyphs::CONTENT_GUTTER,
                            Style::default().fg(state.theme.text_faint),
                        ),
                        Span::styled(wrapped, Style::default().fg(state.theme.text_muted)),
                    ]));
                }
            }
            lines.push(Line::default());
            lines.extend(selection_lines_windowed(
                selection,
                inner_height.max(4),
                &state.theme,
            ));
            let callout = Callout {
                tone: CalloutTone::Warning,
                title: None,
                body: "Project extensions run code inside this workspace. Trust only repositories you control.",
            };
            let hints = [
                KeyHint {
                    key: "enter",
                    label: "confirm",
                },
                KeyHint {
                    key: "esc",
                    label: "deny",
                },
            ];
            let bottom = render_action_bar(&hints, false, width, &state.theme);
            screen_metrics = Some(render_dock_with_metrics(
                frame,
                area,
                title_left,
                Vec::new(),
                lines,
                Some(callout),
                bottom,
                *scroll,
                &state.theme,
            ));
            OverlayRenderResult::default()
        }
        Overlay::ModelEffort(picker) => {
            let input = crate::models::render_model_effort_dock(frame, area, picker, &state.theme)
                .map(|(row, start_col, prefix_cols)| OverlayInputMetrics {
                    row,
                    start_col,
                    inner_width,
                    prefix_cols,
                    masked: false,
                });
            OverlayRenderResult {
                input,
                screen: None,
            }
        }
        Overlay::StudyOffer(offer) => {
            let title_left = vec![Span::styled(
                " auto mode · project study",
                Style::default()
                    .fg(state.theme.accent)
                    .add_modifier(Modifier::BOLD),
            )];
            let lines = crate::modes::render(offer, &state.theme);
            let callout = Callout {
                tone: CalloutTone::Info,
                title: None,
                body: "Studying the workspace records project conventions in .agents/memory/ for safer auto-mode decisions.",
            };
            let hints = [
                KeyHint {
                    key: "enter",
                    label: "confirm",
                },
                KeyHint {
                    key: "esc",
                    label: "skip",
                },
            ];
            let bottom = render_action_bar(&hints, false, width, &state.theme);
            screen_metrics = Some(render_dock_with_metrics(
                frame,
                area,
                title_left,
                Vec::new(),
                lines,
                Some(callout),
                bottom,
                0,
                &state.theme,
            ));
            OverlayRenderResult::default()
        }
        _ => OverlayRenderResult::default(),
    };
    result.screen = screen_metrics;
    result
}

pub fn draw_screen(
    frame: &mut Frame,
    state: &AppState,
    overlay: &Overlay,
    area: Rect,
) -> OverlayRenderResult {
    let width = area.width as usize;
    let inner_width = width.saturating_sub(2).max(20);
    let list_budget = area.height.saturating_sub(10).max(4) as usize;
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
            let input =
                crate::onboarding::draw_onboarding_screen(frame, area, flow, &status, &state.theme)
                    .map(|(row, start_col, prefix_cols)| OverlayInputMetrics {
                        row,
                        start_col,
                        inner_width,
                        prefix_cols,
                        masked: false,
                    });
            OverlayRenderResult {
                input,
                screen: None,
            }
        }
        Overlay::Config(surface) => {
            let input = crate::config::draw_config_screen(frame, area, surface, &state.theme).map(
                |(row, start_col, prefix_cols)| OverlayInputMetrics {
                    row,
                    start_col,
                    inner_width,
                    prefix_cols,
                    masked: false,
                },
            );
            OverlayRenderResult {
                input,
                screen: None,
            }
        }
        Overlay::Tree(tree_state) => {
            crate::tree::render_tree(frame, area, tree_state, &state.theme);
            OverlayRenderResult::default()
        }
        Overlay::Login(flow) => {
            let masked = matches!(
                &flow.stage,
                crate::login::LoginStage::EnterCredential { .. }
            ) || matches!(
                &flow.stage,
                crate::login::LoginStage::CustomProvider(form)
                    if form.step == crate::login::CustomProviderStep::ApiKey
            );
            let (lines, input_line) =
                crate::login::render(flow, inner_width, list_budget, &state.theme);
            let title = if flow.logout { "logout" } else { "connect" };
            let hints = crate::login::action_hints(flow);
            let bottom = render_action_bar(&hints, true, width, &state.theme);
            screen_metrics = Some(render_screen_with_metrics(
                frame,
                area,
                ScreenFrame {
                    breadcrumbs: &[title],
                    right_chips: Vec::new(),
                    body: lines,
                    callout: None,
                    bottom_line: bottom,
                    scroll: 0,
                },
                &state.theme,
            ));
            let input = input_line.map(|(line, prefix_cols)| OverlayInputMetrics {
                row: area.y + 2 + line as u16,
                start_col: area.x,
                inner_width,
                prefix_cols,
                masked,
            });
            OverlayRenderResult {
                input,
                screen: None,
            }
        }
        Overlay::Help { scroll } => {
            let lines = help::render(&state.keymap, inner_width, &state.theme);
            let hints = help::action_hints();
            let bottom = render_action_bar(&hints, false, width, &state.theme);
            screen_metrics = Some(render_screen_with_metrics(
                frame,
                area,
                ScreenFrame {
                    breadcrumbs: &["keys & commands"],
                    right_chips: Vec::new(),
                    body: lines,
                    callout: None,
                    bottom_line: bottom,
                    scroll: *scroll,
                },
                &state.theme,
            ));
            OverlayRenderResult::default()
        }
        Overlay::SessionPicker(picker) => {
            let (lines, input_line) =
                crate::sessions::render_picker(picker, inner_width, list_budget, &state.theme);
            let hints = crate::sessions::action_hints();
            let bottom = render_action_bar(&hints, true, width, &state.theme);
            screen_metrics = Some(render_screen_with_metrics(
                frame,
                area,
                ScreenFrame {
                    breadcrumbs: &["resume"],
                    right_chips: Vec::new(),
                    body: lines,
                    callout: None,
                    bottom_line: bottom,
                    scroll: 0,
                },
                &state.theme,
            ));
            let input = input_line.map(|(line, prefix_cols)| OverlayInputMetrics {
                row: area.y + 2 + line as u16,
                start_col: area.x,
                inner_width,
                prefix_cols,
                masked: false,
            });
            OverlayRenderResult {
                input,
                screen: None,
            }
        }
        Overlay::Plan(editor) => {
            let (lines, input_line) =
                crate::plans::render(editor, inner_width, list_budget, &state.theme);
            let hints = crate::plans::action_hints(editor);
            let bottom = render_action_bar(&hints, true, width, &state.theme);
            screen_metrics = Some(render_screen_with_metrics(
                frame,
                area,
                ScreenFrame {
                    breadcrumbs: &["plan"],
                    right_chips: Vec::new(),
                    body: lines,
                    callout: None,
                    bottom_line: bottom,
                    scroll: 0,
                },
                &state.theme,
            ));
            let input = input_line.map(|(line, prefix_cols)| OverlayInputMetrics {
                row: area.y + 2 + line as u16,
                start_col: area.x,
                inner_width,
                prefix_cols,
                masked: false,
            });
            OverlayRenderResult {
                input,
                screen: None,
            }
        }
        Overlay::Btw(overlay) => {
            let lines = crate::btw::render(overlay, inner_width, &state.theme);
            let hints = crate::btw::action_hints();
            let bottom = render_action_bar(&hints, false, width, &state.theme);
            screen_metrics = Some(render_screen_with_metrics(
                frame,
                area,
                ScreenFrame {
                    breadcrumbs: &["btw"],
                    right_chips: Vec::new(),
                    body: lines,
                    callout: None,
                    bottom_line: bottom,
                    scroll: overlay.scroll,
                },
                &state.theme,
            ));
            OverlayRenderResult::default()
        }
        Overlay::Context {
            report,
            totals,
            scroll,
        } => {
            let lines = crate::context::render_with_totals(
                report,
                totals.as_ref(),
                inner_width,
                &state.theme,
            );
            let hints = crate::context::action_hints();
            let bottom = render_action_bar(&hints, false, width, &state.theme);
            screen_metrics = Some(render_screen_with_metrics(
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
            ));
            OverlayRenderResult::default()
        }
        Overlay::Diff { diff, scroll } => {
            let mut lines = crate::diff::render(diff, inner_width, &state.theme);
            if lines.is_empty() {
                lines.push(Line::from(Span::styled(
                    "no diff hunks to display",
                    Style::default().fg(state.theme.text_muted),
                )));
            }
            let hints = crate::diff::action_hints();
            let bottom = render_action_bar(&hints, false, width, &state.theme);
            screen_metrics = Some(render_screen_with_metrics(
                frame,
                area,
                ScreenFrame {
                    breadcrumbs: &["diff"],
                    right_chips: Vec::new(),
                    body: lines,
                    callout: None,
                    bottom_line: bottom,
                    scroll: *scroll,
                },
                &state.theme,
            ));
            OverlayRenderResult::default()
        }
        Overlay::TaskOutput {
            task_id,
            output,
            scroll,
        } => {
            let lines =
                crate::tasks::output_lines(task_id, output.as_deref(), inner_width, &state.theme);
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
            let bottom = render_action_bar(&hints, false, width, &state.theme);
            screen_metrics = Some(render_screen_with_metrics(
                frame,
                area,
                ScreenFrame {
                    breadcrumbs: &["task", task_id.as_str()],
                    right_chips: Vec::new(),
                    body: lines,
                    callout: None,
                    bottom_line: bottom,
                    scroll: *scroll,
                },
                &state.theme,
            ));
            OverlayRenderResult::default()
        }
        Overlay::Subtask(flow) => {
            let (lines, input_line) =
                crate::subtask::overlay_lines(flow, inner_width, list_budget, &state.theme);
            let hints = crate::subtask::action_hints(flow);
            let bottom = render_action_bar(&hints, true, width, &state.theme);
            screen_metrics = Some(render_screen_with_metrics(
                frame,
                area,
                ScreenFrame {
                    breadcrumbs: &["subtask"],
                    right_chips: Vec::new(),
                    body: lines,
                    callout: None,
                    bottom_line: bottom,
                    scroll: 0,
                },
                &state.theme,
            ));
            let input = input_line.map(|(line, prefix_cols)| OverlayInputMetrics {
                row: area.y + 2 + line as u16,
                start_col: area.x,
                inner_width,
                prefix_cols,
                masked: false,
            });
            OverlayRenderResult {
                input,
                screen: None,
            }
        }
        Overlay::Workflow(flow) => {
            let (lines, input_line) =
                crate::workflows::overlay_lines(flow, inner_width, list_budget, &state.theme);
            let hints = crate::workflows::action_hints(flow);
            let bottom = render_action_bar(&hints, true, width, &state.theme);
            screen_metrics = Some(render_screen_with_metrics(
                frame,
                area,
                ScreenFrame {
                    breadcrumbs: &["workflow"],
                    right_chips: Vec::new(),
                    body: lines,
                    callout: None,
                    bottom_line: bottom,
                    scroll: 0,
                },
                &state.theme,
            ));
            let input = input_line.map(|(line, prefix_cols)| OverlayInputMetrics {
                row: area.y + 2 + line as u16,
                start_col: area.x,
                inner_width,
                prefix_cols,
                masked: false,
            });
            OverlayRenderResult {
                input,
                screen: None,
            }
        }
        Overlay::Research(flow) => {
            let (lines, input_line) =
                crate::research::overlay_lines(flow, inner_width, &state.theme);
            let hints = crate::research::action_hints(flow);
            let bottom = render_action_bar(&hints, true, width, &state.theme);
            screen_metrics = Some(render_screen_with_metrics(
                frame,
                area,
                ScreenFrame {
                    breadcrumbs: &["research"],
                    right_chips: Vec::new(),
                    body: lines,
                    callout: None,
                    bottom_line: bottom,
                    scroll: 0,
                },
                &state.theme,
            ));
            let input = input_line.map(|(line, prefix_cols)| OverlayInputMetrics {
                row: area.y + 2 + line as u16,
                start_col: area.x,
                inner_width,
                prefix_cols,
                masked: false,
            });
            OverlayRenderResult {
                input,
                screen: None,
            }
        }
        _ => OverlayRenderResult::default(),
    };
    result.screen = screen_metrics;
    result
}

pub fn draw_menu(
    frame: &mut Frame,
    menu: &composer::Menu,
    composer_area: Rect,
    state: &AppState,
    hit_map: &mut HitMap,
) {
    let max_rows = 8usize;
    let lines = selection_lines_windowed(&menu.selection, max_rows, &state.theme);
    if lines.is_empty() {
        return;
    }
    let box_height = (lines.len() as u16 + 1)
        .min(composer_area.y.saturating_sub(1))
        .max(2);
    let box_width = composer_area.width.min(64).max(24.min(composer_area.width));
    let y = composer_area.y.saturating_sub(box_height + 1);
    let area = Rect::new(composer_area.x, y, box_width, box_height);
    let mut rendered = vec![Line::from(Span::styled(
        glyphs::HAIRLINE.repeat(box_width as usize),
        Style::default().fg(state.theme.border),
    ))];
    rendered.extend(lines);
    let mut block = Block::default();
    if state.theme.surface != Color::Reset {
        block = block.style(Style::default().bg(state.theme.surface));
    }
    frame.render_widget(Clear, area);
    frame.render_widget(Paragraph::new(rendered).block(block), area);
    hit_map.push_scroll_zone(area, ScrollZone::CompletionMenu);
    let (start, window) = menu.selection.window(max_rows);
    for row in 0..window.len() {
        hit_map.push_target(
            Rect::new(area.x, area.y.saturating_add(1 + row as u16), area.width, 1),
            HitTarget::CompletionItem(start + row),
        );
    }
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
