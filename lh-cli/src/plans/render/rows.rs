use lh_core::api::session::{PlanEntry, PlanEntryPriority, PlanEntryStatus};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::{tr, tr_replace};
use crate::{
    plans::{
        checklist::{status_color, status_glyph},
        editor::PlanEditor,
        strings,
    },
    theme::Theme,
    transcript::{display_width, wrap_line},
    ui::{
        HitMap, HitTarget, PanelSpec, PanelTone, ScrollZone, ScrollbarZone, glyphs,
        render_section_box,
        viewport::{LineWindow, LineWindowView, ViewportHit, draw_line_window},
    },
};

struct PlanRows {
    lines: Vec<Line<'static>>,
    hits: Vec<ViewportHit>,
    line_entries: Vec<usize>,
    selected_line: usize,
}

impl PlanRows {
    fn entry_at_line(&self, line: usize) -> Option<usize> {
        self.line_entries.get(line).copied()
    }
}

pub(super) fn draw_plan_list(
    frame: &mut Frame,
    area: Rect,
    editor: &PlanEditor,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: bool,
) {
    if area.height < 3 || area.width < 10 {
        return;
    }
    let inner_width = area.width.saturating_sub(2) as usize;
    let row_data = build_rows(editor, inner_width, theme);
    let total_lines = row_data.lines.len();
    let viewport = area.height.saturating_sub(2) as usize;
    let max_offset = total_lines.saturating_sub(viewport);
    let offset = editor
        .scroll_offset
        .unwrap_or_else(|| {
            row_data
                .selected_line
                .saturating_sub(viewport / 2)
                .min(max_offset)
        })
        .min(max_offset);
    let end_line = (offset + viewport).min(total_lines);
    let start_entry = row_data
        .entry_at_line(offset)
        .map(|entry| entry + 1)
        .unwrap_or(0);
    let end_entry = row_data
        .entry_at_line(end_line.saturating_sub(1))
        .map(|entry| entry + 1)
        .unwrap_or(0);
    let badge = if editor.entries.is_empty() {
        String::new()
    } else {
        tr_replace(
            strings::SHOWING,
            &[
                ("%{start}", start_entry.to_string()),
                ("%{end}", end_entry.max(start_entry).to_string()),
                ("%{total}", editor.entries.len().to_string()),
            ],
        )
    };
    let (inner, _) = render_section_box(
        frame,
        area,
        &PanelSpec {
            title: Some(&tr(strings::LIST_TITLE)),
            badge: if badge.is_empty() { None } else { Some(&badge) },
            focused: editor.edit.is_none(),
            tone: PanelTone::Default,
            fill_bg: Some(theme.surface_raised),
        },
        false,
        theme,
    );
    hit_map.push_selection_region(inner);
    if editor.entries.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::raw(glyphs::EMPTY_GUTTER),
                Span::styled(
                    tr(strings::EMPTY_BODY),
                    Style::default().fg(theme.text_muted),
                ),
            ])),
            inner,
        );
        hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
        return;
    }
    let mut window = LineWindow::new(row_data.lines);
    window.hits = if editor.edit.is_some() {
        Vec::new()
    } else {
        row_data.hits
    };
    window.follow_line = editor
        .scroll_offset
        .is_none()
        .then_some(row_data.selected_line);
    draw_line_window(
        frame,
        inner,
        &window,
        LineWindowView {
            scroll: editor.scroll_offset,
            scroll_zone: ScrollZone::OverlayList,
            scrollbar_zone: ScrollbarZone::OverlayList,
            dragging,
        },
        hit_map,
        theme,
    );
}

fn build_rows(editor: &PlanEditor, width: usize, theme: &Theme) -> PlanRows {
    let mut lines = Vec::new();
    let mut hits = Vec::new();
    let mut line_entries = Vec::new();
    let mut selected_line = 0usize;
    let content_width = width.saturating_sub(12).max(8);
    for (index, entry) in editor.entries.iter().enumerate() {
        if index == editor.selected {
            selected_line = lines.len();
        }
        let wrapped = wrap_line(&entry.content, content_width);
        let wrapped = if wrapped.is_empty() {
            vec![String::new()]
        } else {
            wrapped
        };
        for (part_index, part) in wrapped.iter().enumerate() {
            let line_index = lines.len();
            lines.push(plan_row_line(
                entry,
                part,
                part_index == 0,
                index == editor.selected && editor.edit.is_none(),
                width,
                theme,
            ));
            line_entries.push(index);
            if part_index == 0 {
                hits.push(ViewportHit {
                    line: line_index,
                    start_col: 2,
                    end_col: 5,
                    target: HitTarget::PlanStatusToggle(index),
                });
            }
            hits.push(ViewportHit {
                line: line_index,
                start_col: if part_index == 0 { 5 } else { 0 },
                end_col: width,
                target: HitTarget::PlanRow(index),
            });
        }
    }
    PlanRows {
        lines,
        hits,
        line_entries,
        selected_line,
    }
}

fn plan_row_line(
    entry: &PlanEntry,
    content: &str,
    first: bool,
    focused: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let mut spans = Vec::new();
    let gutter = if focused {
        glyphs::FOCUS_GUTTER
    } else {
        glyphs::EMPTY_GUTTER
    };
    spans.push(Span::styled(
        gutter,
        if focused {
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        },
    ));
    if first {
        spans.push(Span::styled(
            status_glyph(entry.status),
            Style::default().fg(status_color(entry.status, theme)),
        ));
    } else {
        spans.push(Span::raw("   "));
    }
    spans.push(Span::raw(" "));
    if first {
        let (label, color) = priority_label_color(entry, theme);
        spans.push(Span::styled(
            format!("{label:<6}"),
            Style::default().fg(color),
        ));
    } else {
        spans.push(Span::raw("      "));
    }
    let content_style = if focused {
        Style::default()
            .fg(theme.text_strong)
            .add_modifier(Modifier::BOLD)
    } else if entry.status == PlanEntryStatus::Completed {
        Style::default().fg(theme.text_faint)
    } else {
        Style::default().fg(theme.text)
    };
    spans.push(Span::styled(content.to_owned(), content_style));
    if focused {
        for span in &mut spans {
            span.style = span.style.patch(Style::default().bg(theme.row_focus_bg));
        }
    }
    let used: usize = spans
        .iter()
        .map(|span| display_width(span.content.as_ref()))
        .sum();
    if focused && used < width {
        spans.push(Span::styled(
            " ".repeat(width - used),
            Style::default().bg(theme.row_focus_bg),
        ));
    }
    Line::from(spans)
}

fn priority_label_color(entry: &PlanEntry, theme: &Theme) -> (String, ratatui::style::Color) {
    match entry.priority {
        PlanEntryPriority::High => (tr(strings::PRIORITY_HIGH), theme.warning),
        PlanEntryPriority::Medium => (tr(strings::PRIORITY_MEDIUM), theme.accent),
        PlanEntryPriority::Low => (tr(strings::PRIORITY_LOW), theme.text_muted),
    }
}
