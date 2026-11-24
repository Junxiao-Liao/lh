//! Frame drawing: composes the layout regions and renders the transcript,
//! status, composer, menus and overlays into a ratatui frame. The only I/O is
//! the frame itself; all content is computed from the app state.

use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{
    app::state::{AppState, Overlay},
    composer, help, layout,
    selection::Selection,
    status_line::{StatusInfo, status_line},
    transcript::{RenderCache, render_viewport},
};

pub fn draw(frame: &mut Frame, state: &AppState, cache: &mut RenderCache) {
    let area = frame.area();
    let composer_lines = state
        .active_session()
        .map(|session| session.composer.lines().len() as u16)
        .unwrap_or(1);
    let task_count = state
        .active_session()
        .map(crate::app::update::footer_count)
        .unwrap_or(0);
    let regions = layout::compute(
        area.width,
        area.height,
        composer_lines,
        state.tabs.len(),
        task_count,
    );

    draw_header(frame, state, regions.header);
    if let Some(tabs) = regions.tabs {
        draw_tabs(frame, state, tabs);
    }

    if let Some(session) = state.active_session() {
        let lines = render_viewport(
            &session.transcript,
            regions.transcript.width as usize,
            regions.transcript.height as usize,
            &state.theme,
            cache,
        );
        frame.render_widget(Paragraph::new(lines), regions.transcript);

        #[cfg(feature = "bundled")]
        let sandbox = Some(match &session.sandbox_summary {
            Some(summary) => format!("{} {}", rust_i18n::t!("status.sandbox_on"), summary),
            None => rust_i18n::t!("status.sandbox_on").to_string(),
        });
        #[cfg(not(feature = "bundled"))]
        let sandbox = None;
        let info = StatusInfo {
            mode: state.mode.clone(),
            model: session.model.clone(),
            generation_rate: session.generation.rate(),
            running: session.running_turn,
            elapsed_ms: session.turn_started_ms.map(|start| crate::engine::now_ms().0.saturating_sub(start) as u64).unwrap_or(0),
            queued: session.queued,
            sandbox,
        };
        frame.render_widget(
            Paragraph::new(status_line(&info, regions.status.width as usize, &state.theme)),
            regions.status,
        );

        let editor_lines = composer::render_editor(
            &session.composer,
            regions.composer.width as usize,
            &state.theme,
            state.overlay.is_none(),
        );
        frame.render_widget(Paragraph::new(editor_lines), regions.composer);

        if let Some(menu) = &session.menu {
            draw_menu(frame, menu, regions.composer, state);
        }

        if let Some(tasks_area) = regions.tasks {
            let lines = crate::tasks::footer_lines(
                &session.tasks,
                &session.children,
                state.footer.selection,
                state.footer.focused,
                tasks_area.width as usize,
                &state.theme,
            );
            frame.render_widget(Paragraph::new(lines), tasks_area);
        }
    }

    if let Some(message) = &state.status_message {
        let line = Line::from(Span::styled(
            message.clone(),
            Style::default().fg(state.theme.warning),
        ));
        frame.render_widget(Paragraph::new(line), regions.header);
    }

    if let Some(overlay) = &state.overlay {
        draw_overlay(frame, state, overlay, area);
    }
}

fn draw_header(frame: &mut Frame, state: &AppState, area: Rect) {
    let title = state
        .tabs
        .entries()
        .get(state.tabs.active_index())
        .map(|entry| entry.title.clone())
        .unwrap_or_default();
    let text = format!("lh · {} · {} · {title}", state.workspace_name, state.mode);
    let line = Line::from(Span::styled(
        text,
        Style::default().fg(state.theme.text_strong).add_modifier(Modifier::BOLD),
    ));
    frame.render_widget(Paragraph::new(line), area);
}

fn draw_tabs(frame: &mut Frame, state: &AppState, area: Rect) {
    let mut spans = Vec::new();
    for (index, entry) in state.tabs.entries().iter().enumerate() {
        let active = index == state.tabs.active_index();
        let style = if active {
            Style::default().fg(state.theme.accent).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(state.theme.text_muted)
        };
        let label = if entry.title.is_empty() { &entry.id } else { &entry.title };
        spans.push(Span::styled(format!(" {label} "), style));
        spans.push(Span::styled("│", Style::default().fg(state.theme.border)));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn draw_menu(frame: &mut Frame, menu: &composer::Menu, composer_area: Rect, state: &AppState) {
    let visible = menu.selection.visible();
    let height = (visible.len() as u16).min(8);
    if height == 0 {
        return;
    }
    let area = Rect::new(
        composer_area.x,
        composer_area.y.saturating_sub(height),
        composer_area.width.min(50),
        height,
    );
    frame.render_widget(
        Paragraph::new(selection_lines(&menu.selection, &state.theme)),
        area,
    );
}

pub(crate) fn selection_lines(selection: &Selection, theme: &crate::theme::Theme) -> Vec<Line<'static>> {
    let focused = selection.selected_position();
    selection
        .visible()
        .into_iter()
        .enumerate()
        .map(|(position, (_, label))| {
            let marker = if position == focused { "> " } else { "  " };
            let style = if position == focused {
                Style::default().fg(theme.accent).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.text)
            };
            Line::from(Span::styled(format!("{marker}{label}"), style))
        })
        .collect()
}

fn draw_overlay(frame: &mut Frame, state: &AppState, overlay: &Overlay, area: Rect) {
    let (lines, width) = match overlay {
        Overlay::Approval { view, .. } => (
            crate::approval::render(view, 60, &state.theme),
            60,
        ),
        Overlay::Config(surface) => (
            crate::config::render(surface, 70, &state.theme),
            70,
        ),
        Overlay::Login(flow) => (crate::login::render(flow, 70, &state.theme), 70),
        Overlay::Help => (help::render(&state.keymap, &state.theme), 70),
        Overlay::SessionPicker(picker) => (selection_lines(&picker.selection, &state.theme), 70),
        Overlay::ModelPicker(picker) => (selection_lines(&picker.selection, &state.theme), 70),
        Overlay::Tree { selection, .. } => (selection_lines(selection, &state.theme), 70),
        Overlay::Plan(editor) => (crate::plans::render(editor, 70, &state.theme), 70),
        Overlay::Btw(overlay) => (crate::btw::render(overlay, 70, &state.theme), 70),
        Overlay::StudyOffer(offer) => (crate::modes::render(offer, &state.theme), 60),
        Overlay::Context { report, scroll } => {
            let lines = crate::context::render(report, 60, &state.theme);
            let scrolled: Vec<Line<'static>> = lines.into_iter().skip(*scroll).collect();
            (scrolled, 60)
        }
        Overlay::Diff { diff, scroll } => {
            let lines = crate::diff::render(diff, 70, &state.theme);
            let scrolled: Vec<Line<'static>> = lines.into_iter().skip(*scroll).collect();
            (scrolled, 70)
        }
        Overlay::TaskOutput { task_id, output, scroll } => {
            let lines = crate::tasks::output_lines(task_id, output.as_deref(), 70, &state.theme);
            let scrolled: Vec<Line<'static>> = lines.into_iter().skip(*scroll).collect();
            (scrolled, 70)
        }
        Overlay::Subtask(flow) => (crate::subtask::overlay_lines(flow, 70, &state.theme), 70),
        Overlay::Workflow(flow) => (crate::workflows::overlay_lines(flow, 70, &state.theme), 70),
        Overlay::Research(flow) => (crate::research::overlay_lines(flow, 70, &state.theme), 70),
        Overlay::Trust { name, summary, selection, .. } => {
            let mut lines = vec![Line::from(Span::styled(
                rust_i18n::t!("app.trust_title", name = name.as_str()).to_string(),
                Style::default().fg(state.theme.accent).add_modifier(Modifier::BOLD),
            ))];
            for line in summary.lines() {
                lines.push(Line::from(Span::styled(
                    line.to_owned(),
                    Style::default().fg(state.theme.text_muted),
                )));
            }
            lines.extend(selection_lines(selection, &state.theme));
            (lines, 70)
        }
    };
    let height = (lines.len() as u16).min(area.height.saturating_sub(2));
    let width = (width as u16).min(area.width.saturating_sub(2));
    let rect = centered(area, width, height);
    frame.render_widget(Paragraph::new(lines).alignment(Alignment::Left), rect);
}

fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let x = area.x + (area.width.saturating_sub(width)) / 2;
    let y = area.y + (area.height.saturating_sub(height)) / 2;
    Rect::new(x, y, width, height)
}