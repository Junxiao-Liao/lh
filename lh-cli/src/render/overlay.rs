use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Padding, Paragraph},
};

use crate::{
    app::state::{AppState, Overlay},
    composer, help,
    models::{ModelPickerTarget, PickerContinuation},
    onboarding::OnboardingStatus,
    selection::Selection,
    theme::Theme,
};

#[derive(Clone, Copy, Debug)]
pub struct OverlayInputMetrics {
    pub row: u16,
    pub start_col: u16,
    pub inner_width: usize,
    pub prefix_cols: usize,
    pub masked: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct SliderTrackMetrics {
    pub row: u16,
    pub start_col: u16,
    pub width: usize,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct OverlayRenderResult {
    pub input: Option<OverlayInputMetrics>,
    pub slider: Option<SliderTrackMetrics>,
}

pub fn dock_height(overlay: Option<&Overlay>, width: u16, max_height: u16) -> u16 {
    let Some(overlay) = overlay else {
        return 0;
    };
    let inner_width = width.saturating_sub(4).max(20) as usize;
    let content_lines = match overlay {
        Overlay::Approval { view, .. } => {
            crate::approval::render(view, inner_width, &crate::theme::default_theme()).len()
        }
        Overlay::Trust {
            summary, selection, ..
        } => summary.lines().count() + selection.len() + 4,
        _ => return 0,
    };
    ((content_lines as u16) + 3)
        .min(max_height.saturating_mul(2) / 3)
        .max(6)
}

pub fn draw_dock(frame: &mut Frame, state: &AppState, overlay: &Overlay, area: Rect) {
    if area.height < 3 || area.width < 10 {
        return;
    }
    let inner_width = area.width.saturating_sub(4).max(16) as usize;
    let inner_height = area.height.saturating_sub(3) as usize;
    let (title, lines, scroll, hint) = match overlay {
        Overlay::Approval { view, scroll, .. } => (
            view.title.clone(),
            crate::approval::render(view, inner_width, &state.theme),
            *scroll,
            "up/down choose · pgup/pgdn scroll · enter confirm · esc deny".to_owned(),
        ),
        Overlay::Trust {
            name,
            summary,
            selection,
            scroll,
            ..
        } => {
            let mut lines = Vec::new();
            for line in summary.lines() {
                for wrapped in crate::transcript::wrap_line(line, inner_width) {
                    lines.push(Line::from(Span::styled(
                        wrapped,
                        Style::default().fg(state.theme.text_muted),
                    )));
                }
            }
            lines.push(Line::default());
            lines.extend(selection_lines_windowed(
                selection,
                inner_height.max(4),
                &state.theme,
            ));
            (
                rust_i18n::t!("app.trust_title", name = name.as_str()).to_string(),
                lines,
                *scroll,
                "up/down choose · enter confirm · esc deny".to_owned(),
            )
        }
        _ => return,
    };
    render_framed_box(frame, area, &title, lines, scroll, &hint, &state.theme, true);
}

pub fn draw_menu(frame: &mut Frame, menu: &composer::Menu, composer_area: Rect, state: &AppState) {
    let max_rows = 8usize;
    let lines = selection_lines_windowed(&menu.selection, max_rows, &state.theme);
    if lines.is_empty() {
        return;
    }
    let total = menu.selection.len();
    let title = match menu.kind {
        composer::MenuKind::Commands => format!("commands ({total})"),
        composer::MenuKind::Files => format!("files ({total})"),
    };
    let box_height = (lines.len() as u16 + 2)
        .min(composer_area.y.saturating_sub(1))
        .max(3);
    let box_width = composer_area.width.min(64).max(24.min(composer_area.width));
    let y = composer_area.y.saturating_sub(box_height + 1);
    let area = Rect::new(composer_area.x, y, box_width, box_height);
    let mut block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(state.theme.border_focus))
        .title(Span::styled(
            format!(" {title} "),
            Style::default()
                .fg(state.theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .title_bottom(Span::styled(
            " tab/enter accept · esc close ",
            Style::default().fg(state.theme.text_faint),
        ));
    if state.theme.surface_raised != Color::Reset {
        block = block.style(Style::default().bg(state.theme.surface_raised));
    }
    frame.render_widget(Clear, area);
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

pub fn draw_overlay(
    frame: &mut Frame,
    state: &AppState,
    overlay: &Overlay,
    area: Rect,
) -> OverlayRenderResult {
    if matches!(overlay, Overlay::Approval { .. } | Overlay::Trust { .. }) {
        return OverlayRenderResult::default();
    }
    let modal_width = responsive_width(area.width);
    let inner_width = modal_width.saturating_sub(4).max(20) as usize;
    let max_modal_height = area.height.saturating_sub(2).max(5);
    let list_budget = max_modal_height.saturating_sub(7).max(4) as usize;

    let mut input_spec: Option<(usize, usize, bool)> = None;
    let mut slider_spec: Option<crate::models::SliderRenderMeta> = None;

    let (title, lines, scroll, hint) = match overlay {
        Overlay::Config(surface) => {
            let (lines, meta) =
                crate::config::render(surface, inner_width, list_budget, &state.theme);
            if let Some((line, prefix)) = meta.input_line {
                input_spec = Some((line, prefix, false));
            }
            slider_spec = meta.slider;
            (
                "config".to_owned(),
                lines,
                0,
                crate::config::footer_hint(surface),
            )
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
            if let Some((line, prefix)) = input_line {
                input_spec = Some((line, prefix, masked));
            }
            let title = if flow.logout { "logout" } else { "connect" };
            (title.to_owned(), lines, 0, crate::login::footer_hint(flow))
        }
        Overlay::Help { scroll } => (
            "help".to_owned(),
            help::render(&state.keymap, inner_width, &state.theme),
            *scroll,
            "up/down/pgup/pgdn scroll · esc or f1 close".to_owned(),
        ),
        Overlay::SessionPicker(picker) => {
            let (lines, input_line) =
                crate::sessions::render_picker(picker, inner_width, list_budget, &state.theme);
            if let Some((line, prefix)) = input_line {
                input_spec = Some((line, prefix, false));
            }
            (
                "resume session".to_owned(),
                lines,
                0,
                "type to fuzzy-search · up/down move · enter open · esc close".to_owned(),
            )
        }
        Overlay::ModelPicker(picker) => {
            let (lines, input_line) =
                crate::models::render_model_picker(picker, inner_width, list_budget, &state.theme);
            if let Some((line, prefix)) = input_line {
                input_spec = Some((line, prefix, false));
            }
            let hint = match &picker.target {
                ModelPickerTarget::AutoModeReviewer => format!(
                    "type search · tab scope [{}] · enter save & enter auto · ctrl+k skip · esc cancel",
                    picker.scope.as_str()
                ),
                _ => format!(
                    "type to fuzzy-search · tab save scope [{}] · enter select · esc close",
                    picker.scope.as_str()
                ),
            };
            (picker.title(), lines, 0, hint)
        }
        Overlay::EffortPicker(picker) => {
            let (lines, meta) =
                crate::models::render_effort_picker(picker, inner_width, &state.theme);
            input_spec = Some((meta.input_line, meta.input_col_offset, false));
            slider_spec = Some(meta);
            let esc_label = match &picker.continuation {
                PickerContinuation::Close => "esc close",
                _ => "esc skip",
            };
            (
                picker.title().to_owned(),
                lines,
                0,
                format!(
                    "left/right or drag bar or type 0..1 · tab scope [{}] · enter save · {esc_label}",
                    picker.scope.as_str()
                ),
            )
        }
        Overlay::Onboarding(flow) => {
            let connected_providers: Vec<&str> = state
                .providers
                .iter()
                .filter(|p| p.configured)
                .map(|p| p.id.as_str())
                .collect();
            let available_providers: Vec<&str> = state
                .providers
                .iter()
                .map(|p| p.id.as_str())
                .collect();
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
                installed_extensions: &state.installed_extensions,
            };
            (
                "setup".to_owned(),
                crate::onboarding::render(flow, &status, inner_width, &state.theme),
                0,
                crate::onboarding::footer_hint(flow),
            )
        }
        Overlay::Tree { selection, .. } => {
            let mut lines = Vec::new();
            if !selection.filter().is_empty() {
                lines.push(Line::from(Span::styled(
                    format!("search: {}_", selection.filter()),
                    Style::default().fg(state.theme.text_strong),
                )));
            }
            if selection.is_empty() {
                lines.push(Line::from(Span::styled(
                    "no conversation turns available to rewind",
                    Style::default().fg(state.theme.text_muted),
                )));
            } else {
                lines.extend(selection_lines_windowed(selection, list_budget, &state.theme));
            }
            (
                "rewind conversation".to_owned(),
                lines,
                0,
                "type to filter · up/down choose · enter rewind · esc close".to_owned(),
            )
        }
        Overlay::Plan(editor) => {
            let (lines, input_line) =
                crate::plans::render(editor, inner_width, list_budget, &state.theme);
            if let Some((line, prefix)) = input_line {
                input_spec = Some((line, prefix, false));
            }
            (
                "session plan".to_owned(),
                lines,
                0,
                crate::plans::footer_hint(editor),
            )
        }
        Overlay::Btw(overlay) => (
            "side question (/btw)".to_owned(),
            crate::btw::render(overlay, inner_width, &state.theme),
            overlay.scroll,
            "up/down/pgup/pgdn scroll · enter or esc close".to_owned(),
        ),
        Overlay::StudyOffer(offer) => (
            "auto mode project study".to_owned(),
            crate::modes::render(offer, &state.theme),
            0,
            "up/down choose · enter confirm · esc skip".to_owned(),
        ),
        Overlay::Context { report, scroll } => (
            "context window".to_owned(),
            crate::context::render(report, inner_width, &state.theme),
            *scroll,
            "up/down/pgup/pgdn scroll · esc close".to_owned(),
        ),
        Overlay::Diff { diff, scroll } => {
            let mut lines = crate::diff::render(diff, inner_width, &state.theme);
            if lines.is_empty() {
                lines.push(Line::from(Span::styled(
                    "no diff hunks to display",
                    Style::default().fg(state.theme.text_muted),
                )));
            }
            (
                "diff review".to_owned(),
                lines,
                *scroll,
                "up/down/pgup/pgdn scroll · esc close".to_owned(),
            )
        }
        Overlay::TaskOutput {
            task_id,
            output,
            scroll,
        } => (
            format!("task output · {task_id}"),
            crate::tasks::output_lines(task_id, output.as_deref(), inner_width, &state.theme),
            *scroll,
            "up/down/pgup/pgdn scroll · esc close".to_owned(),
        ),
        Overlay::Subtask(flow) => {
            let (lines, input_line) =
                crate::subtask::overlay_lines(flow, inner_width, list_budget, &state.theme);
            if let Some((line, prefix)) = input_line {
                input_spec = Some((line, prefix, false));
            }
            (
                "delegate subtask".to_owned(),
                lines,
                0,
                crate::subtask::footer_hint(flow),
            )
        }
        Overlay::Workflow(flow) => {
            let (lines, input_line) =
                crate::workflows::overlay_lines(flow, inner_width, list_budget, &state.theme);
            if let Some((line, prefix)) = input_line {
                input_spec = Some((line, prefix, false));
            }
            (
                "run dynamic workflow".to_owned(),
                lines,
                0,
                crate::workflows::footer_hint(flow),
            )
        }
        Overlay::Research(flow) => {
            let (lines, input_line) =
                crate::research::overlay_lines(flow, inner_width, &state.theme);
            if let Some((line, prefix)) = input_line {
                input_spec = Some((line, prefix, false));
            }
            (
                "research run".to_owned(),
                lines,
                0,
                crate::research::footer_hint(flow),
            )
        }
        Overlay::Approval { .. } | Overlay::Trust { .. } => return OverlayRenderResult::default(),
    };

    let desired_height = (lines.len() as u16 + 4).clamp(6, max_modal_height);
    let rect = centered(area, modal_width, desired_height);
    render_framed_box(frame, rect, &title, lines, scroll, &hint, &state.theme, false);

    let content_x = rect.x + 2;
    let content_y = rect.y + 1;
    let input = input_spec.map(|(line, prefix_cols, masked)| OverlayInputMetrics {
        row: content_y + line as u16,
        start_col: content_x,
        inner_width,
        prefix_cols,
        masked,
    });
    let slider = slider_spec.map(|meta| SliderTrackMetrics {
        row: content_y + meta.track_line as u16,
        start_col: content_x + meta.track_col_offset as u16,
        width: meta.track_width,
    });
    OverlayRenderResult { input, slider }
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
            let marker = if is_focused { "› " } else { "  " };
            let style = if is_focused {
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.text)
            };
            Line::from(Span::styled(format!("{marker}{label}"), style))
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

#[allow(clippy::too_many_arguments)]
fn render_framed_box(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    lines: Vec<Line<'static>>,
    scroll: usize,
    hint: &str,
    theme: &Theme,
    accent_border: bool,
) {
    let inner_height = area.height.saturating_sub(2) as usize;
    let total = lines.len();
    let max_scroll = total.saturating_sub(inner_height);
    let clamped_scroll = scroll.min(max_scroll);
    let visible: Vec<Line<'static>> = lines
        .into_iter()
        .skip(clamped_scroll)
        .take(inner_height)
        .collect();

    let title_label = if total > inner_height && inner_height > 0 {
        let end = (clamped_scroll + inner_height).min(total);
        format!(" {title} ({}-{end}/{total}) ", clamped_scroll + 1)
    } else {
        format!(" {title} ")
    };

    let border_color = if accent_border {
        theme.border_focus
    } else {
        theme.border
    };
    let mut block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(border_color))
        .padding(Padding::horizontal(1))
        .title(Span::styled(
            title_label,
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .title_bottom(Span::styled(
            format!(" {hint} "),
            Style::default().fg(theme.text_faint),
        ));
    if theme.surface_raised != Color::Reset {
        block = block.style(Style::default().bg(theme.surface_raised));
    }

    frame.render_widget(Clear, area);
    frame.render_widget(
        Paragraph::new(visible)
            .alignment(Alignment::Left)
            .block(block),
        area,
    );
}

fn responsive_width(terminal_width: u16) -> u16 {
    if terminal_width <= 60 {
        terminal_width.saturating_sub(2).max(20)
    } else {
        let pct = (terminal_width as u32 * 82 / 100) as u16;
        pct.clamp(56, 112).min(terminal_width.saturating_sub(2))
    }
}

fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let w = width.min(area.width);
    let h = height.min(area.height);
    let x = area.x + (area.width.saturating_sub(w)) / 2;
    let y = area.y + (area.height.saturating_sub(h)) / 2;
    Rect::new(x, y, w, h)
}
