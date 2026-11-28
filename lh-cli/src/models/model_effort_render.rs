use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{
    cascade::ModelSlot,
    effort::{effort_label, format_effort},
    model_effort::{ModelEffortFocus, ModelEffortPicker},
};
use crate::{
    composer::Editor,
    theme::Theme,
    transcript::display_width,
    ui::{
        Callout, CalloutTone, KeyHint, glyphs, render_action_bar, render_callout,
        render_chip_group, render_dock, render_segmented, truncate_ellipsis,
    },
};

pub fn render_model_effort_body(
    picker: &ModelEffortPicker,
    width: usize,
    list_budget: usize,
    theme: &Theme,
) -> (Vec<Line<'static>>, Option<(usize, usize)>) {
    let mut lines = Vec::new();
    let filter_line_idx = lines.len();
    let filter_focused = picker.focus == ModelEffortFocus::Models && !picker.numeric_mode;
    lines.push(render_input_row(
        "filter",
        &picker.search_editor,
        "type to filter",
        filter_focused,
        width,
        theme,
    ));
    let filter_cursor = Some((filter_line_idx, 10));

    if picker.loading {
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(
            format!(
                "{}Loading model catalogs from installed providers...",
                glyphs::EMPTY_GUTTER
            ),
            Style::default().fg(theme.text_muted),
        )));
        return (lines, filter_cursor);
    }

    if picker.providers.is_empty() {
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(
            format!(
                "{}{} No provider extensions are installed.",
                glyphs::EMPTY_GUTTER,
                glyphs::WARN
            ),
            Style::default()
                .fg(theme.warning)
                .add_modifier(Modifier::BOLD),
        )));
        return (lines, filter_cursor);
    }

    if picker.models.is_empty() {
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(
            format!(
                "{}{} No models available from installed providers yet.",
                glyphs::EMPTY_GUTTER,
                glyphs::WARN
            ),
            Style::default().fg(theme.warning),
        )));
        for warning in picker.warnings.iter().take(2) {
            for wrapped in crate::transcript::wrap_line(warning, width.saturating_sub(4).max(16)) {
                lines.push(Line::from(Span::styled(
                    format!("{}{wrapped}", glyphs::EMPTY_GUTTER),
                    Style::default().fg(theme.text_faint),
                )));
            }
        }
        return (lines, filter_cursor);
    }

    if picker.selection.is_empty() {
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(
            format!(
                "{}No models match '{}'.",
                glyphs::EMPTY_GUTTER,
                picker.selection.filter()
            ),
            Style::default().fg(theme.warning),
        )));
        return (lines, filter_cursor);
    }

    let effective_budget = list_budget.max(3);
    let focused_pos = picker.selection.selected_position();
    let (start, slice) = picker.selection.window(effective_budget);
    for (offset, (orig_idx, _)) in slice.into_iter().enumerate() {
        let is_selected = start + offset == focused_pos;
        if picker.has_inherit_row && orig_idx == 0 {
            lines.push(render_inherit_row(picker, is_selected, width, theme));
        } else {
            let model_idx = if picker.has_inherit_row {
                orig_idx - 1
            } else {
                orig_idx
            };
            if let Some((provider, entry)) = picker.models.get(model_idx) {
                lines.push(render_model_row(
                    picker,
                    provider,
                    entry,
                    is_selected,
                    width,
                    theme,
                ));
            }
        }
    }

    let total = picker.selection.len();
    if total > effective_budget {
        let end = (start + effective_budget).min(total);
        lines.push(Line::from(Span::styled(
            format!(
                "{}showing {}-{end} of {total}",
                glyphs::EMPTY_GUTTER,
                start + 1
            ),
            Style::default().fg(theme.text_faint),
        )));
    }

    lines.push(Line::default());
    let effort_line_idx = lines.len();
    let (effort_line, effort_cursor_col) = render_effort_row(picker, width, theme);
    lines.push(effort_line);

    let cursor = if picker.numeric_mode {
        Some((effort_line_idx, effort_cursor_col))
    } else {
        filter_cursor
    };
    (lines, cursor)
}

pub fn render_model_effort_dock(
    frame: &mut Frame,
    area: Rect,
    picker: &ModelEffortPicker,
    theme: &Theme,
) -> Option<(u16, u16, usize)> {
    if area.width == 0 || area.height == 0 {
        return None;
    }
    let slot_name = picker.slot.label().to_ascii_lowercase();
    let title_left = vec![
        Span::styled(
            "model",
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(" · ", Style::default().fg(theme.text_faint)),
        Span::styled(slot_name, Style::default().fg(theme.text_muted)),
    ];
    let scope_idx = match picker.scope {
        lh_core::WriteScope::Project => 0,
        lh_core::WriteScope::Global => 1,
    };
    let title_right = render_chip_group(
        "scope",
        &["project", "global"],
        scope_idx,
        Some("tab"),
        theme,
    );

    let callout = Callout {
        tone: CalloutTone::Info,
        title: None,
        body: picker.slot.description(),
    };
    let callout_rows = render_callout(&callout, area.width as usize, theme).len();
    let middle_height = (area.height as usize).saturating_sub(4);
    let list_budget = middle_height
        .saturating_sub(callout_rows + 4)
        .max(3);

    let (body, cursor) = render_model_effort_body(picker, area.width as usize, list_budget, theme);

    let enter_label = if picker.is_inherit_selected() {
        "inherit"
    } else {
        "select"
    };
    let mut hints = vec![KeyHint {
        key: "enter",
        label: enter_label,
    }];
    if picker.highlighted_supports_reasoning() {
        hints.push(KeyHint {
            key: "←→",
            label: "effort",
        });
    }
    if picker.auto_mode_skip {
        hints.push(KeyHint {
            key: "ctrl+k",
            label: "skip auto",
        });
    } else {
        hints.push(KeyHint {
            key: "tab",
            label: "scope",
        });
    }
    hints.push(KeyHint {
        key: "esc",
        label: "cancel",
    });

    let bottom_line = render_action_bar(&hints, true, area.width as usize, theme);
    render_dock(
        frame,
        area,
        title_left,
        title_right,
        body,
        Some(callout),
        bottom_line,
        0,
        theme,
    );

    cursor.map(|(line_idx, col_offset)| (area.y + 2 + line_idx as u16, area.x, col_offset))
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

    let gutter = row_gutter(is_selected, picker.focus == ModelEffortFocus::Models, theme);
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
    Line::from(spans)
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

    let gutter = row_gutter(is_selected, picker.focus == ModelEffortFocus::Models, theme);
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

    Line::from(spans)
}

fn render_effort_row(
    picker: &ModelEffortPicker,
    width: usize,
    theme: &Theme,
) -> (Line<'static>, usize) {
    let effort_focused = picker.focus == ModelEffortFocus::Effort;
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
        return (Line::from(spans), prefix_cols);
    }

    if picker.numeric_mode {
        let line = render_input_row(
            "effort",
            &picker.effort_editor,
            "0..1",
            true,
            width,
            theme,
        );
        return (line, prefix_cols);
    }

    if !picker.highlighted_supports_reasoning() {
        spans.push(Span::styled(
            "not supported",
            Style::default().fg(theme.text_faint),
        ));
        return (Line::from(spans), prefix_cols);
    }

    let (options, selected) = picker.highlighted_effort_options();
    if options.is_empty() {
        let text = format!(
            "{} ({})",
            format_effort(picker.effort),
            effort_label(picker.effort)
        );
        spans.push(Span::styled(text, Style::default().fg(theme.text)));
        return (Line::from(spans), prefix_cols);
    }

    let option_refs: Vec<&str> = options.iter().map(String::as_str).collect();
    spans.extend(render_segmented(
        &option_refs,
        selected,
        effort_focused || picker.slot == ModelSlot::Primary || picker.highlighted_model().is_some(),
        theme,
    ));
    (Line::from(spans), prefix_cols)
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
    let max_body = width.saturating_sub(label.len() + 8).max(10);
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
