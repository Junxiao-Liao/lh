use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use crate::{
    login::render_inline_field,
    render::selection_lines_windowed,
    theme::Theme,
};

use super::{
    effort::EffortPicker,
    effort_slider::EffortSlider,
    picker::{ModelPicker, ModelPickerTarget},
};

pub struct SliderRenderMeta {
    pub track_line: usize,
    pub track_col_offset: usize,
    pub track_width: usize,
    pub input_line: usize,
    pub input_col_offset: usize,
}

pub fn render_model_picker(
    picker: &ModelPicker,
    width: usize,
    list_budget: usize,
    theme: &Theme,
) -> (Vec<Line<'static>>, Option<(usize, usize)>) {
    let active = picker.active_model.as_deref().unwrap_or("none");
    let providers_text = if picker.providers.is_empty() {
        "none installed".to_owned()
    } else {
        picker.providers.join(", ")
    };
    let mut lines = Vec::new();
    if matches!(picker.target, ModelPickerTarget::AutoModeReviewer) {
        lines.push(Line::from(Span::styled(
            "Auto mode uses a fast reviewer model to check risky commands before running them.",
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD),
        )));
        lines.push(Line::from(Span::styled(
            "Search and pick a reviewer model below (Ctrl+K skips auto mode to the next permission mode).",
            Style::default().fg(theme.text_muted),
        )));
        lines.push(Line::default());
    }
    lines.push(Line::from(vec![
        Span::styled("current: ", Style::default().fg(theme.text_faint)),
        Span::styled(
            active.to_owned(),
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ·  save to: ", Style::default().fg(theme.text_faint)),
        Span::styled(
            picker.scope.as_str().to_owned(),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
    ]));
    lines.push(Line::from(vec![
        Span::styled("providers: ", Style::default().fg(theme.text_faint)),
        Span::styled(providers_text, Style::default().fg(theme.text_muted)),
    ]));
    let search_line = lines.len();
    lines.push(render_inline_field(
        "search: ",
        &picker.search_editor,
        false,
        width,
        theme,
    ));
    lines.push(Line::default());

    if picker.loading {
        lines.push(Line::from(Span::styled(
            "Loading model catalogs from installed provider extensions...",
            Style::default().fg(theme.text_muted),
        )));
        return (lines, Some((search_line, 8)));
    }

    if picker.providers.is_empty() {
        lines.push(Line::from(Span::styled(
            "No provider extensions are installed.",
            Style::default()
                .fg(theme.warning)
                .add_modifier(Modifier::BOLD),
        )));
        for guidance in [
            "Run /connect to add a custom provider interactively, or run `lh install official` for OpenRouter, OpenAI, Anthropic & Gemini.",
        ] {
            for wrapped in crate::transcript::wrap_line(guidance, width.max(20)) {
                lines.push(Line::from(Span::styled(
                    wrapped,
                    Style::default().fg(theme.text_muted),
                )));
            }
        }
        return (lines, Some((search_line, 8)));
    }

    if picker.models.is_empty() {
        lines.push(Line::from(Span::styled(
            "No models available from installed providers yet.",
            Style::default().fg(theme.warning),
        )));
        lines.push(Line::from(Span::styled(
            "Run /connect to add a provider API key or custom provider, then try again.",
            Style::default().fg(theme.text_muted),
        )));
        for warning in &picker.warnings {
            for wrapped in crate::transcript::wrap_line(warning, width.max(20)) {
                lines.push(Line::from(Span::styled(
                    wrapped,
                    Style::default().fg(theme.text_faint),
                )));
            }
        }
        return (lines, Some((search_line, 8)));
    }

    if !picker.show_list() {
        lines.push(Line::from(Span::styled(
            t!("models.search_hint", count = picker.models.len()).to_string(),
            Style::default().fg(theme.text_muted),
        )));
        if !picker.warnings.is_empty() {
            lines.push(Line::default());
            for warning in picker.warnings.iter().take(3) {
                for wrapped in crate::transcript::wrap_line(warning, width.max(20)) {
                    lines.push(Line::from(Span::styled(
                        wrapped,
                        Style::default().fg(theme.text_faint),
                    )));
                }
            }
        }
        return (lines, Some((search_line, 8)));
    }

    if picker.selection.is_empty() {
        lines.push(Line::from(Span::styled(
            t!("models.no_matches", query = picker.selection.filter()).to_string(),
            Style::default().fg(theme.warning),
        )));
        return (lines, Some((search_line, 8)));
    }
    lines.extend(selection_lines_windowed(&picker.selection, list_budget, theme));
    (lines, Some((search_line, 8)))
}

pub fn render_effort_picker(
    picker: &EffortPicker,
    width: usize,
    theme: &Theme,
) -> (Vec<Line<'static>>, SliderRenderMeta) {
    render_effort_slider(
        &picker.slider,
        Some(picker.scope.as_str()),
        width,
        theme,
    )
}

pub fn render_effort_slider(
    slider: &EffortSlider,
    scope_label: Option<&str>,
    width: usize,
    theme: &Theme,
) -> (Vec<Line<'static>>, SliderRenderMeta) {
    let mut lines = Vec::new();
    let mut header = vec![Span::styled(
        "0 = off · closer to 1 = deeper reasoning (mapped to model's supported levels)",
        Style::default().fg(theme.text_muted),
    )];
    if let Some(scope) = scope_label {
        header.push(Span::styled("  ·  save: ", Style::default().fg(theme.text_faint)));
        header.push(Span::styled(
            scope.to_owned(),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ));
    }
    lines.push(Line::from(header));
    lines.push(Line::default());

    let track_width = width.saturating_sub(24).clamp(16, 40);
    let filled = ((slider.value * track_width as f64).round() as usize).min(track_width);
    let fill_bar = "█".repeat(filled);
    let empty_bar = "░".repeat(track_width.saturating_sub(filled));

    let track_line = lines.len();
    let track_col_offset = 6;
    lines.push(Line::from(vec![
        Span::styled(" 0.0 [", Style::default().fg(theme.text_faint)),
        Span::styled(fill_bar, Style::default().fg(theme.accent)),
        Span::styled(empty_bar, Style::default().fg(theme.border)),
        Span::styled("] 1.0  ", Style::default().fg(theme.text_faint)),
        Span::styled(
            format!("{} ({})", slider.value_string(), slider.summary_band()),
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD),
        ),
    ]));

    let mapped_text = if slider.model_levels.is_empty() {
        match &slider.model_name {
            Some(model) => format!("model: {model} · level: {} (default provider mapping)", slider.summary_band()),
            None => format!("level: {}", slider.summary_band()),
        }
    } else {
        let mapped = slider.mapped_level().unwrap_or("off");
        let choices = slider.model_levels.join(" / ");
        match &slider.model_name {
            Some(model) => format!("model: {model} · sends: {mapped} (supports: off / {choices})"),
            None => format!("sends: {mapped} (supports: off / {choices})"),
        }
    };
    lines.push(Line::from(Span::styled(
        mapped_text,
        Style::default().fg(theme.text_faint),
    )));
    lines.push(Line::default());

    let input_line = lines.len();
    lines.push(render_inline_field(
        "value (0..1): ",
        &slider.editor,
        false,
        width,
        theme,
    ));

    let meta = SliderRenderMeta {
        track_line,
        track_col_offset,
        track_width,
        input_line,
        input_col_offset: 14,
    };
    (lines, meta)
}
