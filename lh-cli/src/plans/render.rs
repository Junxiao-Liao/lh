use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::{
    checklist::{header, status_color, status_glyph},
    editor::PlanEditor,
    strings,
};
use lh_core::{PlanEntry, PlanEntryPriority};

use crate::{
    theme::Theme,
    transcript::{display_width, wrap_line},
    ui::viewport::{LineWindow, ViewportHit, draw_line_window},
    ui::{
        HitMap, HitTarget, KeyHint, OverlayInputMetrics, PanelSpec, PanelTone, ScreenFrame,
        ScreenRenderMetrics, ScrollZone, ScrollbarZone, glyphs, register_action_bar_keys,
        render_action_bar_with_hits, render_input_line, render_screen_with_metrics_hits,
        render_section_box, truncate_ellipsis,
    },
};

pub struct PlanOverlayRender {
    pub input: Option<OverlayInputMetrics>,
    pub screen: ScreenRenderMetrics,
}

fn tr(key: &str) -> String {
    t!(key).to_string()
}

fn tr_replace(key: &str, replacements: &[(&str, String)]) -> String {
    let mut text = tr(key);
    for (token, value) in replacements {
        text = text.replace(token, value);
    }
    text
}

pub fn draw_plan_screen(
    frame: &mut Frame,
    area: Rect,
    editor: &PlanEditor,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: bool,
) -> PlanOverlayRender {
    let width = area.width as usize;
    let hint_pairs = hint_texts(editor);
    let hints: Vec<KeyHint> = hint_pairs
        .iter()
        .map(|(key, label)| KeyHint {
            key,
            label: label.as_str(),
        })
        .collect();
    let action_bar = render_action_bar_with_hits(&hints, false, width, theme);
    let metrics = render_screen_with_metrics_hits(
        frame,
        area,
        ScreenFrame {
            breadcrumbs: &[&tr(strings::CRUMB)],
            right_chips: Vec::new(),
            body: Vec::new(),
            callout: None,
            bottom_line: action_bar.line.clone(),
            scroll: 0,
        },
        theme,
        hit_map,
    );
    register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);

    let body = metrics.body_area;
    if body.width == 0 || body.height == 0 {
        return PlanOverlayRender {
            input: None,
            screen: metrics,
        };
    }

    if editor.edit.is_some() {
        return draw_plan_editing_body(frame, body, metrics, editor, theme, hit_map, dragging);
    }

    if body.width < 12 || body.height < 4 {
        return PlanOverlayRender {
            input: None,
            screen: metrics,
        };
    }

    draw_plan_header(frame, body, editor, theme);
    let message_height = if editor.message.is_some() && body.height >= 7 {
        1
    } else {
        0
    };
    let list_y = body.y.saturating_add(2);
    let list_height = body.height.saturating_sub(2 + message_height);
    let list_area = Rect::new(body.x, list_y, body.width, list_height);
    draw_plan_list(frame, list_area, editor, theme, hit_map, dragging);

    if message_height > 0
        && let Some(message) = &editor.message
    {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                truncate_ellipsis(message, body.width as usize),
                Style::default().fg(if editor.message_is_error {
                    theme.warning
                } else {
                    theme.success
                }),
            ))),
            Rect::new(body.x, list_y.saturating_add(list_height), body.width, 1),
        );
    }
    PlanOverlayRender {
        input: None,
        screen: metrics,
    }
}

fn draw_plan_editing_body(
    frame: &mut Frame,
    body: Rect,
    screen: ScreenRenderMetrics,
    editor: &PlanEditor,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: bool,
) -> PlanOverlayRender {
    let (edit_height, input) = draw_plan_edit(frame, body, editor, theme, hit_map);
    let mut y = body.y.saturating_add(edit_height);
    let mut remaining = body.height.saturating_sub(edit_height);

    if remaining > 0
        && let Some(message) = &editor.message
    {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                truncate_ellipsis(message, body.width as usize),
                Style::default().fg(if editor.message_is_error {
                    theme.warning
                } else {
                    theme.success
                }),
            ))),
            Rect::new(body.x, y, body.width, 1),
        );
        y = y.saturating_add(1);
        remaining = remaining.saturating_sub(1);
    }

    if remaining >= 4 {
        draw_plan_header(
            frame,
            Rect::new(body.x, y, body.width, remaining),
            editor,
            theme,
        );
        y = y.saturating_add(1);
        remaining = remaining.saturating_sub(1);
    }
    if remaining > 0 {
        draw_plan_list(
            frame,
            Rect::new(body.x, y, body.width, remaining),
            editor,
            theme,
            hit_map,
            dragging,
        );
    }

    PlanOverlayRender { input, screen }
}

fn draw_plan_edit(
    frame: &mut Frame,
    body: Rect,
    editor: &PlanEditor,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> (u16, Option<OverlayInputMetrics>) {
    let Some(edit) = &editor.edit else {
        return (0, None);
    };
    if body.height >= 3 {
        let edit_area = Rect::new(body.x, body.y, body.width, 3);
        let (inner, _) = render_section_box(
            frame,
            edit_area,
            &PanelSpec {
                title: Some(&tr(strings::EDIT_TITLE)),
                badge: None,
                focused: true,
                tone: PanelTone::Accent,
                fill_bg: Some(theme.surface_raised),
            },
            false,
            theme,
        );
        hit_map.push_selection_region(inner);
        let input = render_plan_input(frame, inner, edit, theme, hit_map);
        return (3, input);
    }
    let input_area = Rect::new(body.x, body.y, body.width, 1);
    let input = render_plan_input(frame, input_area, edit, theme, hit_map);
    (1, input)
}

fn render_plan_input(
    frame: &mut Frame,
    area: Rect,
    edit: &crate::composer::Editor,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
    if area.width == 0 || area.height == 0 {
        return None;
    }
    frame.render_widget(
        Paragraph::new(render_input_line(
            glyphs::FOCUS_GUTTER,
            None,
            edit,
            false,
            area.width as usize,
            theme,
        )),
        area,
    );
    let input = OverlayInputMetrics {
        row: area.y,
        start_col: area.x,
        inner_width: area.width as usize,
        prefix_cols: display_width(glyphs::FOCUS_GUTTER),
        masked: false,
    };
    hit_map.push_target(
        Rect::new(area.x, area.y, area.width, 1),
        HitTarget::InlineInput(input),
    );
    Some(input)
}

fn draw_plan_header(frame: &mut Frame, area: Rect, editor: &PlanEditor, theme: &Theme) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let header_line = Line::from(vec![
        Span::styled(
            header(&editor.entries),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("  [{}]", tr(strings::SYSTEM_NOTE)),
            Style::default().fg(theme.text_faint),
        ),
    ]);
    frame.render_widget(
        Paragraph::new(header_line),
        Rect::new(area.x, area.y, area.width, 1),
    );
}

fn hint_texts(editor: &PlanEditor) -> Vec<(&'static str, String)> {
    if editor.edit.is_some() {
        return vec![
            ("enter", tr(strings::HINT_SAVE)),
            ("ctrl+u", tr(strings::HINT_CLEAR)),
            ("esc", tr(strings::HINT_CANCEL)),
        ];
    }
    if editor.entries.is_empty() {
        return vec![
            ("a", tr(strings::HINT_ADD)),
            ("esc", tr(strings::HINT_CLOSE)),
        ];
    }
    vec![
        ("enter", tr(strings::HINT_EDIT)),
        ("space", tr(strings::HINT_STATUS)),
        ("p", tr(strings::HINT_PRIORITY)),
        ("a", tr(strings::HINT_ADD)),
        ("d", tr(strings::HINT_DELETE)),
        ("esc", tr(strings::HINT_CLOSE)),
    ]
}

fn draw_plan_list(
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
        editor.scroll_offset,
        ScrollZone::OverlayList,
        ScrollbarZone::OverlayList,
        hit_map,
        dragging,
        theme,
    );
}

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
    } else if entry.status == lh_core::PlanEntryStatus::Completed {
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
