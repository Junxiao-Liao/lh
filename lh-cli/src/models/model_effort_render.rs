use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{
    cascade::short_model_name,
    effort::format_effort,
    model_effort::{ModelEffortStage, ModelEffortPicker},
};
use crate::{
    composer::Editor,
    theme::Theme,
    transcript::display_width,
    ui::{
        HitMap, HitTarget, KeyHint, PanelTone, ScrollbarZone, ScrollbarState, box_lines, glyphs,
        register_action_bar_keys, render_action_bar_with_hits, render_chip_group_with_hits,
        render_dock_with_pinned, render_scrollbar, render_segmented_with_hits, title_row_right_start,
        truncate_ellipsis,
    },
};

type EffortHit = (usize, usize, usize);
type EffortPanelRender = (Vec<Line<'static>>, Vec<EffortHit>, Option<(usize, usize)>);

pub struct ModelListRender {
    pub lines: Vec<Line<'static>>,
    pub cursor: Option<(usize, usize)>,
    pub row_hits: Vec<(usize, usize)>,
    pub list_start_line: usize,
    pub list_height: usize,
    pub total_items: usize,
    pub list_offset: usize,
}

pub(crate) fn render_model_list_panel(
    picker: &ModelEffortPicker,
    width: usize,
    list_budget: usize,
    content_focused: bool,
    theme: &Theme,
) -> ModelListRender {
    render_model_list_panel_at(picker, width, list_budget, content_focused, theme, picker.list_scroll)
}

pub(crate) fn render_model_list_panel_at(
    picker: &ModelEffortPicker,
    width: usize,
    list_budget: usize,
    content_focused: bool,
    theme: &Theme,
    manual_offset: Option<usize>,
) -> ModelListRender {
    let content_width = width.saturating_sub(4).max(1);
    let focused = content_focused && picker.stage == ModelEffortStage::ChooseModel;
    let mut content = Vec::new();
    content.push(render_input_row(
        "filter",
        &picker.search_editor,
        "type to filter",
        focused && !picker.numeric_mode,
        content_width,
        theme,
    ));
    let cursor = (content_focused && !picker.numeric_mode).then_some((1usize, 10usize));
    content.push(Line::default());

    if picker.loading {
        content.push(Line::from(Span::styled(
            "Loading model catalogs from installed providers...",
            Style::default().fg(theme.text_muted),
        )));
        let lines = box_lines(
            Some("Models"),
            None,
            content,
            width,
            focused,
            PanelTone::Default,
            theme,
        );
        return ModelListRender {
            lines,
            cursor,
            row_hits: Vec::new(),
            list_start_line: 3,
            list_height: 0,
            total_items: 0,
            list_offset: 0,
        };
    }

    if picker.providers.is_empty() || picker.models.is_empty() || picker.selection.is_empty() {
        let message = if picker.providers.is_empty() {
            "No provider extensions are installed."
        } else if picker.models.is_empty() {
            "No models available from installed providers yet."
        } else {
            "No models match the current filter."
        };
        content.push(Line::from(Span::styled(
            format!("{} {message}", glyphs::WARN),
            Style::default().fg(theme.warning),
        )));
        for warning in picker.warnings.iter().take(2) {
            for wrapped in crate::transcript::wrap_line(warning, content_width.saturating_sub(2).max(12)) {
                content.push(Line::from(Span::styled(
                    wrapped,
                    Style::default().fg(theme.text_faint),
                )));
            }
        }
        let lines = box_lines(
            Some("Models"),
            None,
            content,
            width,
            focused,
            PanelTone::Default,
            theme,
        );
        return ModelListRender {
            lines,
            cursor,
            row_hits: Vec::new(),
            list_start_line: 3,
            list_height: 0,
            total_items: 0,
            list_offset: 0,
        };
    }

    let effective_budget = list_budget.max(1);
    let focused_pos = picker.selection.selected_position();
    let (start, slice) = match manual_offset {
        Some(offset) => picker.selection.window_at(effective_budget, offset),
        None => picker.selection.window(effective_budget),
    };
    let list_content_start = content.len();
    let mut row_hits = Vec::new();
    for (offset, (orig_idx, _)) in slice.into_iter().enumerate() {
        let position = start + offset;
        let is_selected = position == focused_pos && content_focused;
        let row = if picker.has_inherit_row && orig_idx == 0 {
            render_inherit_row(picker, is_selected, content_width, theme)
        } else {
            let model_idx = if picker.has_inherit_row {
                orig_idx - 1
            } else {
                orig_idx
            };
            picker
                .models
                .get(model_idx)
                .map(|(provider, entry)| {
                    render_model_row(picker, provider, entry, is_selected, content_width, theme)
                })
                .unwrap_or_default()
        };
        row_hits.push((list_content_start + offset + 1, position));
        content.push(row);
    }

    let total = picker.selection.len();
    if total > effective_budget {
        let end = (start + effective_budget).min(total);
        content.push(Line::from(Span::styled(
            format!("showing {}-{end} of {total}", start + 1),
            Style::default().fg(theme.text_faint),
        )));
    }

    let lines = box_lines(
        Some("Models"),
        None,
        content,
        width,
        focused,
        PanelTone::Default,
        theme,
    );
    ModelListRender {
        lines,
        cursor,
        row_hits,
        list_start_line: list_content_start + 1,
        list_height: effective_budget.min(total),
        total_items: total,
        list_offset: start,
    }
}

fn render_effort_row_with_hits(
    picker: &ModelEffortPicker,
    width: usize,
    content_focused: bool,
    theme: &Theme,
) -> (Line<'static>, usize, Vec<(usize, usize, usize)>) {
    let effort_focused = content_focused && picker.stage == ModelEffortStage::ChooseEffort;
    let gutter = row_gutter(effort_focused, true, theme);
    let label_style = if effort_focused {
        Style::default()
            .fg(theme.text_strong)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted)
    };
    let mut spans = vec![gutter, Span::styled("effort   ", label_style)];
    let prefix_cols = 11usize;

    if picker.is_inherit_selected() {
        spans.push(Span::styled(
            format!("{}inherited", glyphs::INHERIT),
            Style::default().fg(theme.text_faint),
        ));
        return (Line::from(spans), prefix_cols, Vec::new());
    }

    if picker.numeric_mode {
        let line = render_input_row(
            "effort ",
            &picker.effort_editor,
            "0..1",
            true,
            width,
            theme,
        );
        return (line, prefix_cols, Vec::new());
    }

    if !picker.highlighted_supports_reasoning() {
        spans.push(Span::styled(
            "not supported",
            Style::default().fg(theme.text_faint),
        ));
        return (Line::from(spans), prefix_cols, Vec::new());
    }

    let (options, selected) = picker.highlighted_effort_options();
    if options.is_empty() {
        spans.push(Span::styled(
            format_effort(picker.effort),
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::styled(
            "  0..1 (type digits, ←→ step)",
            Style::default().fg(theme.text_faint),
        ));
        return (Line::from(spans), prefix_cols, Vec::new());
    }

    let option_refs: Vec<&str> = options.iter().map(String::as_str).collect();
    let segmented = render_segmented_with_hits(
        &option_refs,
        selected,
        effort_focused,
        theme,
    );
    let hits = segmented
        .ranges
        .iter()
        .map(|(start, end, index)| (start + prefix_cols, end + prefix_cols, *index))
        .collect();
    spans.extend(segmented.spans);
    (Line::from(spans), prefix_cols, hits)
}

pub(crate) fn render_effort_panel(
    picker: &ModelEffortPicker,
    width: usize,
    content_focused: bool,
    theme: &Theme,
) -> EffortPanelRender {
    let content_width = width.saturating_sub(4).max(1);
    let (row, prefix_cols, hits) = render_effort_row_with_hits(picker, content_width, content_focused, theme);
    let model_name = picker
        .highlighted_reference()
        .or_else(|| picker.active_model.clone())
        .map(|reference| short_model_name(&reference).to_owned())
        .unwrap_or_else(|| "selected model".to_owned());
    let title = format!("Effort · {model_name}");
    let lines = box_lines(
        Some(&title),
        None,
        vec![row],
        width,
        content_focused && picker.stage == ModelEffortStage::ChooseEffort,
        PanelTone::Default,
        theme,
    );
    let cursor = (content_focused && picker.numeric_mode).then_some((1usize, prefix_cols));
    (lines, hits, cursor)
}


pub fn model_effort_dock_content_height(
    picker: &ModelEffortPicker,
    width: usize,
    theme: &Theme,
) -> usize {
    if picker.in_effort_stage() {
        let (lines, _, _) = render_effort_panel(picker, width, true, theme);
        return lines.len() + 4;
    }
    let list = render_model_list_panel(picker, width, 8, true, theme);
    list.lines.len() + 4
}

pub fn render_model_effort_dock(
    frame: &mut Frame,
    area: Rect,
    picker: &ModelEffortPicker,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging_scrollbar: Option<ScrollbarZone>,
) -> Option<(u16, u16, usize)> {
    if area.width == 0 || area.height == 0 {
        return None;
    }
    let width = area.width as usize;
    let slot_name = picker.slot.label().to_ascii_lowercase();
    let step_name = if picker.in_effort_stage() {
        "step 2 of 2 · choose effort"
    } else {
        "step 1 of 2 · choose model"
    };
    let title_left = vec![
        Span::styled(
            "model",
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(" · ", Style::default().fg(theme.text_faint)),
        Span::styled(slot_name, Style::default().fg(theme.text_muted)),
        Span::styled(" · ", Style::default().fg(theme.text_faint)),
        Span::styled(step_name, Style::default().fg(theme.text_muted)),
    ];
    let scope_idx = match picker.scope {
        lh_core::WriteScope::Project => 0,
        lh_core::WriteScope::Global => 1,
    };
    let chips = render_chip_group_with_hits(
        "scope",
        &["[project]", "[global]"],
        scope_idx,
        Some("ctrl+s"),
        theme,
    );
    let title_right = chips.spans;

    let middle_height = (area.height as usize).saturating_sub(4);
    let mut list_render = None;
    let mut effort_render = None;
    let body_lines = if picker.in_effort_stage() {
        let (lines, hits, cursor) = render_effort_panel(picker, width, true, theme);
        effort_render = Some((hits, cursor));
        lines
    } else {
        let roomy_budget = middle_height.saturating_sub(4).max(1);
        let total_items = picker.selection.len();
        let list_budget = if total_items <= roomy_budget {
            roomy_budget
        } else {
            middle_height.saturating_sub(5).max(1)
        };
        let list = render_model_list_panel(picker, width, list_budget, true, theme);
        let lines = list.lines.clone();
        list_render = Some(list);
        lines
    };

    let mut hints = Vec::new();
    if picker.in_effort_stage() {
        hints.push(KeyHint {
            key: "←→/↑↓",
            label: "choose",
        });
        hints.push(KeyHint {
            key: "enter",
            label: "save",
        });
    } else {
        hints.push(KeyHint {
            key: "↑↓",
            label: "move",
        });
        let enter_label = if picker.is_inherit_selected() {
            "inherit"
        } else if picker.highlighted_supports_reasoning() {
            "next: effort"
        } else {
            "select"
        };
        hints.push(KeyHint {
            key: "enter",
            label: enter_label,
        });
    }
    if picker.auto_mode_skip {
        hints.push(KeyHint {
            key: "ctrl+k",
            label: "skip auto",
        });
    } else {
        hints.push(KeyHint {
            key: "ctrl+s",
            label: "scope",
        });
    }
    hints.push(KeyHint {
        key: "esc",
        label: if picker.in_effort_stage() {
            "back to models"
        } else {
            "cancel"
        },
    });

    let action_bar = render_action_bar_with_hits(&hints, false, width, theme);
    let bottom_line = action_bar.line.clone();
    let metrics = render_dock_with_pinned(
        frame,
        area,
        title_left.clone(),
        title_right.clone(),
        body_lines,
        Vec::new(),
        bottom_line,
        0,
        theme,
        dragging_scrollbar == Some(ScrollbarZone::OverlayPrimary),
    );

    hit_map.push_scroll_zone(metrics.body_area, crate::ui::ScrollZone::OverlayPrimary);

    if let Some(right_start) = title_row_right_start(&title_left, &title_right, width) {
        for (start, end, index) in chips.ranges {
            hit_map.push_target(
                Rect::new(
                    area.x
                        .saturating_add(right_start.min(u16::MAX as usize) as u16)
                        .saturating_add(start as u16),
                    metrics.title_row_y,
                    end.saturating_sub(start).min(u16::MAX as usize) as u16,
                    1,
                ),
                HitTarget::ChipOption { group: 0, index },
            );
        }
    }

    if let Some(list) = &list_render {
        let visible_list_rows = list
            .list_height
            .min((metrics.body_area.height as usize).saturating_sub(list.list_start_line));
        let visible_row_end = list.list_start_line.saturating_add(visible_list_rows);
        if visible_list_rows > 0 {
            hit_map.push_scroll_zone(
                Rect::new(
                    metrics.body_area.x,
                    metrics
                        .body_area
                        .y
                        .saturating_add(list.list_start_line as u16),
                    metrics.body_area.width,
                    visible_list_rows as u16,
                ),
                crate::ui::ScrollZone::OverlayList,
            );
        }
        for (line_index, position) in &list.row_hits {
            if *line_index >= visible_row_end {
                continue;
            }
            hit_map.push_target(
                Rect::new(
                    metrics.body_area.x + 1,
                    metrics.body_area.y.saturating_add(*line_index as u16),
                    metrics.body_area.width.saturating_sub(2),
                    1,
                ),
                HitTarget::ModelRow(*position),
            );
        }

        if list.total_items > visible_list_rows && visible_list_rows > 0 {
            let track = Rect::new(
                metrics
                    .body_area
                    .x
                    .saturating_add(metrics.body_area.width)
                    .saturating_sub(2),
                metrics
                    .body_area
                    .y
                    .saturating_add(list.list_start_line as u16),
                1,
                visible_list_rows as u16,
            );
            if let Some(scrollbar) = render_scrollbar(
                frame,
                track,
                ScrollbarState {
                    total_items: list.total_items,
                    viewport_items: visible_list_rows,
                    offset: list.list_offset,
                },
                theme,
                dragging_scrollbar == Some(ScrollbarZone::OverlayList),
            ) {
                hit_map.push_scrollbar(ScrollbarZone::OverlayList, scrollbar, visible_list_rows);
            }
        }
    }

    if let Some((effort_hits, effort_cursor)) = effort_render {
        for (start, end, index) in effort_hits {
            hit_map.push_target(
                Rect::new(
                    metrics.body_area.x.saturating_add(2 + start as u16),
                    metrics.body_area.y + 1,
                    end.saturating_sub(start).min(u16::MAX as usize) as u16,
                    1,
                ),
                HitTarget::ModelEffortOption(index),
            );
        }
        register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);
        return effort_cursor.and_then(|(line_index, prefix_cols)| {
            (line_index < metrics.body_area.height as usize).then_some((
                metrics.body_area.y.saturating_add(line_index as u16),
                metrics.body_area.x + 2,
                prefix_cols,
            ))
        });
    }

    register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);
    list_render.and_then(|list| {
        list.cursor.and_then(|(line_index, prefix_cols)| {
            (line_index < metrics.body_area.height as usize).then_some((
                metrics.body_area.y.saturating_add(line_index as u16),
                metrics.body_area.x + 2,
                prefix_cols,
            ))
        })
    })
}

fn render_inherit_row(
    picker: &ModelEffortPicker,
    is_selected: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let parent_name = picker
        .slot
        .parent()
        .map(|parent| parent.label().to_ascii_lowercase())
        .unwrap_or_else(|| "primary".to_owned());
    let label = format!("{}inherit {parent_name}", glyphs::INHERIT);
    let summary = picker.inherited_summary.as_deref().unwrap_or("(unset)");

    let gutter = row_gutter(is_selected, picker.stage == ModelEffortStage::ChooseModel, theme);
    let label_style = if is_selected {
        Style::default()
            .fg(theme.text_strong)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_faint)
    };

    let right_limit = width.saturating_sub(1).max(1);
    let name_col = right_limit.saturating_sub(30).clamp(18, 34);
    let clipped_label = truncate_ellipsis(&label, name_col);
    let label_w = display_width(&clipped_label);
    let pad = name_col.saturating_sub(label_w).max(2);
    let mut spans = vec![
        gutter,
        Span::styled(clipped_label, label_style),
        Span::raw(" ".repeat(pad)),
    ];
    let used = 2 + label_w + pad;
    if used < right_limit {
        let clipped_summary = truncate_ellipsis(summary, right_limit - used);
        spans.push(Span::styled(
            clipped_summary,
            Style::default().fg(theme.text_faint),
        ));
    }
    finish_selectable_row(Line::from(spans), is_selected, width, theme)
}

fn render_model_row(
    picker: &ModelEffortPicker,
    provider: &str,
    entry: &lh_core::ModelEntry,
    is_selected: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let reference = format!("{provider}/{}", entry.id);
    let is_active = picker.active_model.as_deref() == Some(reference.as_str());
    let has_reasoning = !entry.thinking_levels.is_empty()
        || entry.thinking_style.is_some()
        || !lh_core::infer_thinking(&reference, None).0.is_empty();

    let gutter = row_gutter(is_selected, picker.stage == ModelEffortStage::ChooseModel, theme);
    let label_style = if is_selected {
        Style::default()
            .fg(theme.text_strong)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };

    let right_limit = width.saturating_sub(1).max(1);
    let show_reasoning = right_limit >= 56;
    let show_ctx = right_limit >= 44;
    let meta_cols = 12
        + if show_ctx { 7 } else { 0 }
        + if show_reasoning { 11 } else { 0 };
    let name_col = right_limit.saturating_sub(meta_cols + 4).clamp(16, 36);

    let prefix_marker = if is_active {
        format!("{} ", glyphs::ON)
    } else {
        String::new()
    };
    let display_name = format!("{prefix_marker}{}", entry.id);
    let clipped_name = truncate_ellipsis(&display_name, name_col);
    let name_w = display_width(&clipped_name);

    let mut spans = vec![gutter];
    if is_active {
        spans.push(Span::styled(
            format!("{} ", glyphs::ON),
            Style::default().fg(theme.success),
        ));
        let clipped_id = truncate_ellipsis(&entry.id, name_col.saturating_sub(2));
        spans.push(Span::styled(clipped_id, label_style));
    } else {
        spans.push(Span::styled(clipped_name, label_style));
    }

    let pad = name_col.saturating_sub(name_w).max(2);
    spans.push(Span::raw(" ".repeat(pad)));
    let mut used = 2 + name_w + pad;

    if used + 6 < right_limit {
        let prov = truncate_ellipsis(provider, 12);
        let prov_w = display_width(&prov);
        spans.push(Span::styled(prov, Style::default().fg(theme.text_muted)));
        let prov_pad = 13usize.saturating_sub(prov_w).max(2);
        used += prov_w;
        if show_ctx && used + prov_pad + 5 <= right_limit {
            spans.push(Span::raw(" ".repeat(prov_pad)));
            used += prov_pad;
            let ctx = entry
                .context_window
                .map(format_context_compact)
                .unwrap_or_default();
            let ctx_w = display_width(&ctx);
            spans.push(Span::styled(ctx, Style::default().fg(theme.text_faint)));
            used += ctx_w;
            if show_reasoning && has_reasoning && used + 12 <= right_limit {
                let r_pad = 7usize.saturating_sub(ctx_w).max(2);
                spans.push(Span::raw(" ".repeat(r_pad)));
                spans.push(Span::styled(
                    "reasoning",
                    Style::default().fg(theme.text_faint),
                ));
            }
        }
    }

    finish_selectable_row(Line::from(spans), is_selected, width, theme)
}

fn finish_selectable_row(
    line: Line<'static>,
    focused: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    if !focused {
        return line;
    }
    let mut spans = line.spans;
    if theme.row_focus_bg != ratatui::style::Color::Reset {
        for span in &mut spans {
            span.style = span.style.bg(theme.row_focus_bg);
        }
    }
    let used: usize = spans
        .iter()
        .map(|span| display_width(span.content.as_ref()))
        .sum();
    if used < width {
        spans.push(Span::styled(
            " ".repeat(width - used),
            Style::default().bg(theme.row_focus_bg),
        ));
    }
    Line::from(spans)
}

fn row_gutter(is_selected: bool, active_focus: bool, theme: &Theme) -> Span<'static> {
    if is_selected {
        let color = if active_focus {
            theme.accent
        } else {
            theme.text_muted
        };
        Span::styled(
            glyphs::FOCUS_GUTTER,
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        )
    } else {
        Span::raw(glyphs::EMPTY_GUTTER)
    }
}

fn render_input_row(
    label: &str,
    editor: &Editor,
    placeholder: &str,
    focused: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    render_input_row_impl(label, editor, placeholder, focused, width, theme)
}

fn render_input_row_impl(
    label: &str,
    editor: &Editor,
    placeholder: &str,
    focused: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let mut spans = vec![
        Span::raw(glyphs::EMPTY_GUTTER),
        Span::styled(
            format!("{label}  "),
            Style::default().fg(if focused {
                theme.text_muted
            } else {
                theme.text_faint
            }),
        ),
    ];

    if editor.is_empty() {
        if focused {
            spans.push(Span::styled(
                " ",
                Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::REVERSED),
            ));
        }
        spans.push(Span::styled(
            placeholder.to_owned(),
            Style::default().fg(theme.text_faint),
        ));
        return Line::from(spans);
    }

    let text = editor.text();
    let chars: Vec<char> = text.chars().collect();
    let cursor = editor.cursor().1.min(chars.len());
    let prefix_cols = 2 + display_width(label) + 2;
    let max_body = width.saturating_sub(prefix_cols + 2).max(10);
    let view_start = cursor.saturating_sub(max_body.saturating_sub(1));
    let view_end = (view_start + max_body).min(chars.len());
    let local_cursor = cursor.saturating_sub(view_start);
    let visible = &chars[view_start..view_end];

    let before: String = visible[..local_cursor.min(visible.len())].iter().collect();
    let cursor_ch = visible.get(local_cursor).copied().unwrap_or(' ');
    let after: String = if local_cursor + 1 < visible.len() {
        visible[local_cursor + 1..].iter().collect()
    } else {
        String::new()
    };

    if !before.is_empty() {
        spans.push(Span::styled(before, Style::default().fg(theme.text_strong)));
    }
    if focused {
        spans.push(Span::styled(
            cursor_ch.to_string(),
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::REVERSED),
        ));
    } else if local_cursor < visible.len() {
        spans.push(Span::styled(
            cursor_ch.to_string(),
            Style::default().fg(theme.text),
        ));
    }
    if !after.is_empty() {
        spans.push(Span::styled(after, Style::default().fg(theme.text_strong)));
    }
    Line::from(spans)
}

fn format_context_compact(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        let millions = tokens as f64 / 1_000_000.0;
        if (millions - millions.round()).abs() < 0.05 {
            format!("{}M", millions.round() as u64)
        } else {
            format!("{millions:.1}M")
        }
    } else if tokens >= 1_000 {
        format!("{}k", tokens / 1_000)
    } else {
        format!("{tokens}")
    }
}
