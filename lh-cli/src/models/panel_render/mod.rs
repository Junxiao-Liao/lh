mod effort;
mod rows;

use ratatui::{
    style::Style,
    text::{Line, Span},
};
use rust_i18n::t;

pub(crate) use self::effort::render_effort_panel;
use self::rows::{format_context_compact, render_inherit_row, render_input_row, render_model_row};
use crate::{
    models::{
        model_effort::{ModelEffortPicker, ModelEffortStage},
        strings::{
            FILTER_LABEL, FILTER_PLACEHOLDER, INHERIT_ROW, LIST_TITLE, LOADING, NO_MATCH,
            NO_MODELS, NO_PROVIDERS, REASONING, SHOWING_RANGE, SLOT_PRIMARY, UNSET,
        },
    },
    theme::Theme,
    ui::{PanelTone, box_lines, glyphs, wrap_line},
};

pub(crate) struct ModelListRender {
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
        return empty_model_list(content, width, focused, cursor, theme);
    }

    if picker.providers.is_empty() || picker.models.is_empty() || picker.selection.is_empty() {
        return no_models_list(
            picker,
            content,
            width,
            content_width,
            focused,
            cursor,
            theme,
        );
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
                selected_detail = Some(inherit_detail_summary(picker));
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
                .map_or_default(|(provider, entry)| {
                    if is_selected {
                        selected_detail = Some(model_detail_summary(provider, entry));
                    }
                    render_model_row(picker, provider, entry, is_selected, content_width, theme)
                })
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

fn empty_model_list(
    mut content: Vec<Line<'static>>,
    width: usize,
    focused: bool,
    cursor: Option<(usize, usize)>,
    theme: &Theme,
) -> ModelListRender {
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
    ModelListRender {
        lines,
        cursor,
        row_hits: Vec::new(),
        list_start_line: 3,
        list_height: 0,
        total_items: 0,
        list_offset: 0,
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal helper capturing list-panel layout state"
)]
fn no_models_list(
    picker: &ModelEffortPicker,
    mut content: Vec<Line<'static>>,
    width: usize,
    content_width: usize,
    focused: bool,
    cursor: Option<(usize, usize)>,
    theme: &Theme,
) -> ModelListRender {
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
    ModelListRender {
        lines,
        cursor,
        row_hits: Vec::new(),
        list_start_line: 3,
        list_height: 0,
        total_items: 0,
        list_offset: 0,
    }
}

fn model_detail_summary(provider: &str, entry: &lh_core::api::models::ModelEntry) -> String {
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
    parts.join("  ")
}

fn inherit_detail_summary(picker: &ModelEffortPicker) -> String {
    let parent_name = picker.slot.parent().map_or_else(
        || t!(SLOT_PRIMARY).to_ascii_lowercase(),
        |parent| parent.label().to_ascii_lowercase(),
    );
    let unset = t!(UNSET).to_string();
    let summary = picker.inherited_summary.as_deref().unwrap_or(&unset);
    format!("{}  {summary}", t!(INHERIT_ROW, parent = parent_name))
}
