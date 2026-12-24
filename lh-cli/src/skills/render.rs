use std::path::Path;

use lh_core::api::skills::SkillSource;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{strings, view::SkillsView};
use crate::{
    theme::Theme,
    transcript::{display_width, wrap_line},
    ui::{
        Callout, CalloutTone, HitMap, HitTarget, KeyHint, PanelTone, ScreenFrame,
        ScreenRenderMetrics, box_lines,
        glyphs::{EMPTY_GUTTER, FOCUS_GUTTER},
        render_action_bar_with_hits, render_screen_with_metrics_hits, render_section_header,
    },
};

struct SkillLayout {
    lines: Vec<Line<'static>>,
    row_lines: Vec<(usize, usize)>,
    selected_line: Option<usize>,
    box_width: usize,
}

pub fn draw_skills_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    view: &SkillsView,
    roots: (&Path, &Path),
    theme: &Theme,
    hit_map: &mut HitMap,
) -> ScreenRenderMetrics {
    let (workspace_root, home) = roots;
    let width = area.width as usize;
    let viewport_height = area.height.saturating_sub(4) as usize;
    let mut layout = build_layout(view, width, workspace_root, home, theme);
    let needs_scrollbar = viewport_height > 0 && layout.lines.len() > viewport_height;
    if needs_scrollbar && width > 1 {
        layout = build_layout(view, width - 1, workspace_root, home, theme);
    }

    let max_scroll = layout.lines.len().saturating_sub(viewport_height);
    let follow = layout
        .selected_line
        .map_or(0, |line| line.saturating_sub(viewport_height / 2))
        .min(max_scroll);
    let scroll = view.scroll_offset.unwrap_or(follow).min(max_scroll);

    let prefill_label = t!(strings::ACTION_PREFILL).to_string();
    let refresh_label = t!(strings::ACTION_REFRESH).to_string();
    let close_label = t!(strings::ACTION_CLOSE).to_string();
    let mut hint_pairs = Vec::new();
    if !view.rows.is_empty() {
        hint_pairs.push(("↑↓", t!(strings::ACTION_MOVE).to_string()));
    }
    if view.selected_invocation().is_some() {
        hint_pairs.push(("enter", prefill_label));
    }
    hint_pairs.push(("r", refresh_label));
    hint_pairs.push(("esc", close_label));
    let hints: Vec<KeyHint<'_>> = hint_pairs
        .iter()
        .map(|(key, label)| KeyHint {
            key,
            label: label.as_str(),
        })
        .collect();
    let action_bar = render_action_bar_with_hits(&hints, width, theme);
    let skills_title = t!(strings::TITLE).to_string();
    let breadcrumbs_owned = ["lh".to_owned(), skills_title];
    let breadcrumbs: Vec<&str> = breadcrumbs_owned.iter().map(String::as_str).collect();
    let metrics = render_screen_with_metrics_hits(
        frame,
        area,
        ScreenFrame {
            breadcrumbs: &breadcrumbs,
            right_chips: Vec::new(),
            body: layout.lines.clone(),
            callout: view.notice.as_ref().map(|(notice, pending)| Callout {
                tone: if *pending {
                    CalloutTone::Info
                } else {
                    CalloutTone::Warning
                },
                title: None,
                body: notice.as_str(),
            }),
            bottom_line: action_bar.line.clone(),
            scroll,
        },
        theme,
        hit_map,
    );

    register_row_hits(hit_map, metrics.body_area, &layout, scroll);
    if area.height >= 3 {
        register_action_hits(
            hit_map,
            area,
            metrics.bottom_row_y,
            &action_bar,
            &hint_pairs,
        );
    }
    metrics
}

fn register_row_hits(hit_map: &mut HitMap, body_area: Rect, layout: &SkillLayout, scroll: usize) {
    if body_area.height == 0 {
        return;
    }
    let content_width = layout.box_width.saturating_sub(4).min(u16::MAX as usize) as u16;
    let visible_end = scroll.saturating_add(body_area.height as usize);
    for (row_index, line_index) in &layout.row_lines {
        if *line_index < scroll || *line_index >= visible_end {
            continue;
        }
        let y = body_area
            .y
            .saturating_add((*line_index - scroll).min(u16::MAX as usize) as u16);
        hit_map.push_target(
            Rect::new(body_area.x.saturating_add(2), y, content_width, 1),
            HitTarget::SkillRow(*row_index),
        );
    }
}

fn register_action_hits(
    hit_map: &mut HitMap,
    area: Rect,
    bottom_row_y: u16,
    action_bar: &crate::ui::RenderedActionBar,
    hint_pairs: &[(&str, String)],
) {
    for (start, end, index) in &action_bar.hint_ranges {
        let target = match hint_pairs.get(*index).map(|(key, _)| *key) {
            Some("enter") => HitTarget::SkillPrefill,
            Some("r") => HitTarget::SkillRefresh,
            Some("esc") => HitTarget::SkillClose,
            _ => continue,
        };
        hit_map.push_target(
            Rect::new(
                area.x.saturating_add(*start),
                bottom_row_y,
                end.saturating_sub(*start),
                1,
            ),
            target,
        );
    }
}

fn build_layout(
    view: &SkillsView,
    width: usize,
    workspace_root: &Path,
    home: &Path,
    theme: &Theme,
) -> SkillLayout {
    let box_width = width.max(1);
    let mut content = Vec::new();
    let mut content_row_lines = Vec::new();
    let mut selected_content_line = None;

    if view.rows.is_empty() {
        let empty = t!(strings::EMPTY).to_string();
        for line in wrap_line(&empty, box_width.saturating_sub(4).max(1)) {
            content.push(Line::styled(line, Style::default().fg(theme.text_muted)));
        }
    } else {
        let mut current_source = None;
        for (row_index, row) in view.rows.iter().enumerate() {
            if current_source != Some(row.source) {
                if current_source.is_some() {
                    content.push(Line::default());
                }
                content.push(render_section_header(&source_label(row.source), theme));
                current_source = Some(row.source);
            }
            if !view.rows.is_empty() && row_index == view.selected {
                selected_content_line = Some(content.len());
            }
            content_row_lines.push((row_index, content.len()));
            let row_width = box_width.saturating_sub(4);
            let selected = row_index == view.selected;
            content.push(skill_row_line(row, selected, row_width, theme));
            content.push(skill_path_line(
                row,
                display_path(row.path.as_deref(), workspace_root, home),
                selected,
                row_width,
                theme,
            ));
            content_row_lines.push((row_index, content.len() - 1));
        }
    }

    let mut lines = box_lines(
        Some(&t!(strings::LOADED_TITLE)),
        None,
        content,
        box_width,
        true,
        PanelTone::Default,
        theme,
    );
    let row_lines = content_row_lines
        .into_iter()
        .map(|(row, line)| (row, line + 1))
        .collect();
    let selected_line = selected_content_line.map(|line| line + 1);

    if !view.diagnostics.is_empty() {
        lines.push(Line::default());
        let diagnostic_lines = view
            .diagnostics
            .iter()
            .map(|diagnostic| {
                let path = display_path(Some(&diagnostic.path), workspace_root, home);
                Line::from(vec![
                    Span::styled(path, Style::default().fg(theme.warning)),
                    Span::styled(": ", Style::default().fg(theme.text_faint)),
                    Span::styled(
                        diagnostic.detail.clone(),
                        Style::default().fg(theme.text_muted),
                    ),
                ])
            })
            .collect();
        lines.extend(box_lines(
            Some(&t!(strings::DIAGNOSTICS_TITLE)),
            None,
            diagnostic_lines,
            box_width,
            false,
            PanelTone::Warning,
            theme,
        ));
    }

    SkillLayout {
        lines,
        row_lines,
        selected_line,
        box_width,
    }
}

fn skill_row_line(
    row: &super::view::SkillRow,
    selected: bool,
    row_width: usize,
    theme: &Theme,
) -> Line<'static> {
    let invocable = row.invocation.is_some();
    let name_style = if invocable {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted)
    };
    let description = row.description.lines().next().unwrap_or("").trim();
    let mut spans = vec![
        Span::styled(
            if selected { FOCUS_GUTTER } else { EMPTY_GUTTER },
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!("/{}", row.name), name_style),
        Span::raw("  "),
        Span::styled(
            format!("[{}]", source_label(row.source)),
            Style::default().fg(theme.accent_secondary),
        ),
    ];
    if !description.is_empty() {
        spans.push(Span::raw("  "));
        spans.push(Span::styled(
            description.to_owned(),
            Style::default().fg(if selected {
                theme.text_strong
            } else {
                theme.text_muted
            }),
        ));
    }
    Line::from(apply_row_focus(spans, selected, row_width, theme))
}

fn skill_path_line(
    row: &super::view::SkillRow,
    path: String,
    selected: bool,
    row_width: usize,
    theme: &Theme,
) -> Line<'static> {
    let mut spans = vec![
        Span::raw("   "),
        Span::styled(path, Style::default().fg(theme.text_faint)),
    ];
    if let Some(reason) = &row.unavailable_reason {
        spans.push(Span::styled("  -  ", Style::default().fg(theme.text_faint)));
        spans.push(Span::styled(
            reason.clone(),
            Style::default().fg(theme.text_muted),
        ));
    }
    Line::from(apply_row_focus(spans, selected, row_width, theme))
}

fn apply_row_focus(
    mut spans: Vec<Span<'static>>,
    selected: bool,
    row_width: usize,
    theme: &Theme,
) -> Vec<Span<'static>> {
    if !selected || theme.row_focus_bg == Color::Reset {
        return spans;
    }
    for span in &mut spans {
        span.style = span.style.bg(theme.row_focus_bg);
    }
    let used: usize = spans
        .iter()
        .map(|span| display_width(span.content.as_ref()))
        .sum();
    if used < row_width {
        spans.push(Span::styled(
            " ".repeat(row_width - used),
            Style::default().bg(theme.row_focus_bg),
        ));
    }
    spans
}

fn source_label(source: SkillSource) -> String {
    match source {
        SkillSource::Project => t!(strings::GROUP_PROJECT).to_string(),
        SkillSource::User => t!(strings::GROUP_USER).to_string(),
        SkillSource::Builtin => t!(strings::GROUP_BUILTIN).to_string(),
    }
}

fn display_path(path: Option<&Path>, workspace_root: &Path, home: &Path) -> String {
    let Some(path) = path else {
        return t!(strings::EMBEDDED).to_string();
    };
    if let Ok(relative) = path.strip_prefix(workspace_root) {
        let text = relative.display().to_string();
        return if text.is_empty() {
            ".".to_owned()
        } else {
            text
        };
    }
    if let Ok(relative) = path.strip_prefix(home) {
        let text = relative.display().to_string();
        return if text.is_empty() {
            "~".to_owned()
        } else {
            format!("~/{text}")
        };
    }
    path.display().to_string()
}
