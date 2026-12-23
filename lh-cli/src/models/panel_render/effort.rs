use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::rows::{render_input_row, row_gutter};
use crate::{
    models::{
        cascade::short_model_name,
        effort::format_effort,
        model_effort::{ModelEffortPicker, ModelEffortStage},
        strings::{
            EFFORT_LABEL, EFFORT_PLACEHOLDER, EFFORT_TITLE, INHERITED, NOT_SUPPORTED, NUMERIC_HINT,
            SELECTED_MODEL,
        },
    },
    theme::Theme,
    ui::{PanelTone, box_lines, glyphs, render_segmented_with_hits},
};

pub(crate) type EffortHit = (usize, usize, usize);
pub(crate) type EffortPanelRender = (Vec<Line<'static>>, Vec<EffortHit>, Option<(usize, usize)>);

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
        .map_or_else(
            || t!(SELECTED_MODEL).to_string(),
            |reference| short_model_name(&reference).to_owned(),
        );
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
