use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{model_effort::ModelEffortPicker, strings};
use crate::{
    theme::Theme,
    ui::{display_width, glyphs, render_input_line, render_segmented_with_hits, tr, wrap_line},
};

pub(crate) struct EffortChoiceRender {
    pub lines: Vec<Line<'static>>,
    pub effort_line: usize,
    pub option_hits: Vec<(usize, usize, usize)>,
    pub cursor_column: Option<usize>,
}

pub(crate) fn render_effort_choice(
    picker: &ModelEffortPicker,
    width: usize,
    theme: &Theme,
) -> EffortChoiceRender {
    let model_label = tr(strings::MODEL_LABEL);
    let effort_label = tr(strings::EFFORT_LABEL);
    let label_width = display_width(&model_label).max(display_width(&effort_label)) + 2;
    let prefix_columns = display_width(glyphs::FOCUS_GUTTER) + label_width;
    let labelled = |gutter: &str, label: &str| format!("{gutter}{label:<label_width$}");
    let muted = Style::default().fg(theme.text_muted);
    let model = picker
        .highlighted_reference()
        .or_else(|| picker.active_model.clone())
        .unwrap_or_default();
    let mut lines: Vec<Line<'static>> =
        wrap_line(&model, width.saturating_sub(prefix_columns).max(1))
            .into_iter()
            .enumerate()
            .map(|(index, part)| {
                let label = if index == 0 { model_label.as_str() } else { "" };
                Line::from(vec![
                    Span::styled(labelled(glyphs::EMPTY_GUTTER, label), muted),
                    Span::styled(part, Style::default().fg(theme.text)),
                ])
            })
            .collect();
    let effort_line = lines.len();
    if !picker.highlighted_supports_reasoning() {
        lines.push(Line::from(vec![
            Span::styled(labelled(glyphs::EMPTY_GUTTER, &effort_label), muted),
            Span::styled(tr(strings::NOT_SUPPORTED), muted),
        ]));
        return EffortChoiceRender {
            lines,
            effort_line,
            option_hits: Vec::new(),
            cursor_column: None,
        };
    }
    let prefix = labelled(glyphs::FOCUS_GUTTER, &effort_label);
    let (options, selected) = picker.highlighted_effort_options();
    if picker.numeric_mode || options.is_empty() {
        let mut line = render_input_line(&prefix, None, &picker.effort_editor, false, width, theme);
        line.spans
            .push(Span::styled(tr(strings::EFFORT_RANGE), muted));
        lines.push(line);
        return EffortChoiceRender {
            lines,
            effort_line,
            option_hits: Vec::new(),
            cursor_column: Some(prefix_columns),
        };
    }
    let option_names: Vec<&str> = options.iter().map(String::as_str).collect();
    let segmented = render_segmented_with_hits(&option_names, selected, true, theme);
    let label = Span::styled(
        prefix,
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD),
    );
    lines.push(Line::from(
        [label]
            .into_iter()
            .chain(segmented.spans)
            .collect::<Vec<_>>(),
    ));
    EffortChoiceRender {
        lines,
        effort_line,
        option_hits: segmented
            .ranges
            .into_iter()
            .map(|(start, end, index)| (start + prefix_columns, end + prefix_columns, index))
            .collect(),
        cursor_column: None,
    }
}
