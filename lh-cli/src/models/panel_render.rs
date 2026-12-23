use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{
    cascade::short_model_name,
    effort::format_effort,
    model_effort::{ModelEffortPicker, ModelEffortStage},
    strings::{
        EFFORT_LABEL, EFFORT_PLACEHOLDER, EFFORT_TITLE, FILTER_LABEL, FILTER_PLACEHOLDER,
        INHERIT_ROW, INHERITED, LIST_TITLE, LOADING, NO_MATCH, NO_MODELS, NO_PROVIDERS,
        NOT_SUPPORTED, NUMERIC_HINT, REASONING, SELECTED_MODEL, SHOWING_RANGE, SLOT_PRIMARY, UNSET,
    },
};
use crate::{
    composer::Editor,
    theme::Theme,
    ui::{
        PanelTone, box_lines, display_width, glyphs, render_segmented_with_hits, truncate_ellipsis,
        wrap_line,
    },
};

pub(crate) type EffortHit = (usize, usize, usize);
pub(crate) type EffortPanelRender = (Vec<Line<'static>>, Vec<EffortHit>, Option<(usize, usize)>);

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
    render_model_list_panel_at(
        picker,
        width,
        list_budget,
        content_focused,
        theme,
        picker.list_scroll,
    )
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
        &t!(FILTER_LABEL),
        &picker.search_editor,
        &t!(FILTER_PLACEHOLDER),
        focused && !picker.numeric_mode,
        content_width,
        theme,
    ));
    let cursor = (content_focused && !picker.numeric_mode).then_some((1usize, 10usize));
    content.push(Line::default());

    if picker.loading {
        content.push(Line::from(Span::styled(
            t!(LOADING).to_string(),
            Style::default().fg(theme.text_muted),
        )));
        let lines = box_lines(
            Some(t!(LIST_TITLE).as_ref()),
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
            t!(NO_PROVIDERS)
        } else if picker.models.is_empty() {
            t!(NO_MODELS)
        } else {
            t!(NO_MATCH)
        };
        content.push(Line::from(Span::styled(
            format!("{} {message}", glyphs::WARN),
            Style::default().fg(theme.warning),
        )));
        for warning in picker.warnings.iter().take(2) {
            for wrapped in wrap_line(warning, content_width.saturating_sub(2).max(12)) {
                content.push(Line::from(Span::styled(
                    wrapped,
                    Style::default().fg(theme.text_faint),
                )));
            }
        }
        let lines = box_lines(
            Some(t!(LIST_TITLE).as_ref()),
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
    let mut selected_detail: Option<String> = None;
    for (offset, (orig_idx, _)) in slice.into_iter().enumerate() {
        let position = start + offset;
        let is_selected = position == focused_pos && content_focused;
        let row = if picker.has_inherit_row && orig_idx == 0 {
            if is_selected {
                let parent_name = picker
                    .slot
                    .parent()
                    .map(|parent| parent.label().to_ascii_lowercase())
                    .unwrap_or_else(|| t!(SLOT_PRIMARY).to_ascii_lowercase());
                let unset = t!(UNSET).to_string();
                let summary = picker.inherited_summary.as_deref().unwrap_or(&unset);
                selected_detail = Some(format!(
                    "{}  {summary}",
                    t!(INHERIT_ROW, parent = parent_name)
                ));
            }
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
                    if is_selected {
                        let mut parts = vec![format!("{provider}/{}", entry.id)];
                        if let Some(ctx) = entry.context_window {
                            parts.push(format_context_compact(ctx));
                        }
                        if !entry.thinking_levels.is_empty() {
                            parts.push(entry.thinking_levels.join("/"));
                        } else if entry.thinking_style.is_some()
                            || !lh_core::api::models::infer_thinking(&format!("{provider}/{}", entry.id), None)
                                .0
                                .is_empty()
                        {
                            parts.push(t!(REASONING).to_string());
                        }
                        selected_detail = Some(parts.join("  "));
                    }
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
            t!(SHOWING_RANGE, start = start + 1, end = end, total = total).to_string(),
            Style::default().fg(theme.text_faint),
        )));
    }
    if let Some(detail) = selected_detail {
        for wrapped in wrap_line(&detail, content_width.saturating_sub(2).max(1))
            .into_iter()
            .take(2)
        {
            content.push(Line::from(Span::styled(
                format!("{}{wrapped}", glyphs::EMPTY_GUTTER),
                Style::default().fg(theme.text_muted),
            )));
        }
    }

    let lines = box_lines(
        Some(t!(LIST_TITLE).as_ref()),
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

pub(crate) fn render_effort_panel(
    picker: &ModelEffortPicker,
    width: usize,
    content_focused: bool,
    theme: &Theme,
) -> EffortPanelRender {
    let content_width = width.saturating_sub(4).max(1);
    let (row, prefix_cols, hits) =
        render_effort_row_with_hits(picker, content_width, content_focused, theme);
    let model_name = picker
        .highlighted_reference()
        .or_else(|| picker.active_model.clone())
        .map(|reference| short_model_name(&reference).to_owned())
        .unwrap_or_else(|| t!(SELECTED_MODEL).to_string());
    let title = t!(EFFORT_TITLE, model = model_name).to_string();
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
    let mut spans = vec![
        gutter,
        Span::styled(format!("{}   ", t!(EFFORT_LABEL)), label_style),
    ];
    let prefix_cols = 11usize;

    if picker.is_inherit_selected() {
        spans.push(Span::styled(
            format!("{}{}", glyphs::INHERIT, t!(INHERITED)),
            Style::default().fg(theme.text_faint),
        ));
        return (Line::from(spans), prefix_cols, Vec::new());
    }

    if picker.numeric_mode {
        let line = render_input_row(
            &format!("{} ", t!(EFFORT_LABEL)),
            &picker.effort_editor,
            &t!(EFFORT_PLACEHOLDER),
            true,
            width,
            theme,
        );
        return (line, prefix_cols, Vec::new());
    }

    if !picker.highlighted_supports_reasoning() {
        spans.push(Span::styled(
            t!(NOT_SUPPORTED).to_string(),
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
            t!(NUMERIC_HINT).to_string(),
            Style::default().fg(theme.text_faint),
        ));
        return (Line::from(spans), prefix_cols, Vec::new());
    }

    let option_refs: Vec<&str> = options.iter().map(String::as_str).collect();
    let segmented = render_segmented_with_hits(&option_refs, selected, effort_focused, theme);
    let hits = segmented
        .ranges
        .iter()
        .map(|(start, end, index)| (start + prefix_cols, end + prefix_cols, *index))
        .collect();
    spans.extend(segmented.spans);
    (Line::from(spans), prefix_cols, hits)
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
        .unwrap_or_else(|| t!(SLOT_PRIMARY).to_ascii_lowercase());
    let label = format!(
        "{}{}",
        glyphs::INHERIT,
        t!(INHERIT_ROW, parent = parent_name)
    );
    let unset = t!(UNSET).to_string();
    let summary = picker.inherited_summary.as_deref().unwrap_or(&unset);

    let gutter = row_gutter(
        is_selected,
        picker.stage == ModelEffortStage::ChooseModel,
        theme,
    );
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
    entry: &lh_core::api::models::ModelEntry,
    is_selected: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let reference = format!("{provider}/{}", entry.id);
    let is_active = picker.active_model.as_deref() == Some(reference.as_str());
    let has_reasoning = !entry.thinking_levels.is_empty()
        || entry.thinking_style.is_some()
        || !lh_core::api::models::infer_thinking(&reference, None).0.is_empty();

    let gutter = row_gutter(
        is_selected,
        picker.stage == ModelEffortStage::ChooseModel,
        theme,
    );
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
    let meta_cols = 12 + if show_ctx { 7 } else { 0 } + if show_reasoning { 11 } else { 0 };
    let name_col = right_limit.saturating_sub(meta_cols + 4).max(16);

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
                    t!(REASONING).to_string(),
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
