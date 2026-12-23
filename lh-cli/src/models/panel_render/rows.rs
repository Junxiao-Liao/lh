use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use crate::{
    composer::Editor,
    models::{
        model_effort::{ModelEffortPicker, ModelEffortStage},
        strings::{INHERIT_ROW, REASONING, SLOT_PRIMARY, UNSET},
    },
    theme::Theme,
    ui::{display_width, glyphs, truncate_ellipsis},
};

pub(super) fn render_inherit_row(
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

pub(super) fn render_model_row(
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
        || !lh_core::api::models::infer_thinking(&reference, None)
            .0
            .is_empty();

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

pub(super) fn row_gutter(is_selected: bool, active_focus: bool, theme: &Theme) -> Span<'static> {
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

pub(super) fn render_input_row(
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

pub(super) fn format_context_compact(tokens: u64) -> String {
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
