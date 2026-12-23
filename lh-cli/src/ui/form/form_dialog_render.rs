use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::ui::{
    FormControl, FormDialog, FormFieldState, FormFocus, HitMap, HitTarget, PanelSpec, PanelTone,
    glyphs::{CHECK_DONE, CHECK_TODO, EMPTY_GUTTER, FOCUS_GUTTER},
    render_input_line, render_panel, render_segmented_with_hits,
    strings::{CHARS_COUNT, FORM_DEFAULT, FORM_FIX_TO_CONTINUE, FORM_OPTIONAL},
    tr, tr_replace,
};
use crate::{theme::Theme, transcript::display_width, ui::wrap_line};

#[derive(Clone, Copy, Debug, Default)]
pub struct FormRenderMetrics {
    pub content_area: Rect,
    pub scroll: usize,
    pub total_rows: usize,
}

pub fn render_form_dialog(
    frame: &mut Frame,
    area: Rect,
    form: &FormDialog,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> FormRenderMetrics {
    if area.width == 0 || area.height == 0 {
        return FormRenderMetrics::default();
    }
    let inner = render_panel(
        frame,
        area,
        &PanelSpec {
            title: Some(form.spec().title.as_str()),
            badge: None,
            focused: true,
            tone: PanelTone::Accent,
            fill_bg: Some(theme.surface_raised),
        },
        theme,
    );
    if inner.width == 0 || inner.height == 0 {
        return FormRenderMetrics::default();
    }
    hit_map.push_selection_region(inner);

    let width = inner.width as usize;
    let optional_marker = tr(FORM_OPTIONAL);
    let label_width = form
        .spec()
        .fields
        .iter()
        .map(|field| {
            display_width(&field.label)
                + if field.required {
                    2
                } else {
                    display_width(&optional_marker)
                }
        })
        .max()
        .unwrap_or(12)
        .min((width / 2).max(12));
    let mut rows = Vec::new();
    let mut targets: Vec<(usize, usize, usize, HitTarget)> = Vec::new();
    let mut focus_line = 0usize;

    if let Some(intro) = form
        .spec()
        .intro
        .as_ref()
        .filter(|intro| !intro.trim().is_empty())
    {
        rows.push(Line::from(vec![
            Span::raw(EMPTY_GUTTER),
            Span::styled(intro.clone(), Style::default().fg(theme.text_muted)),
        ]));
        rows.push(Line::default());
    }

    for (index, field) in form.spec().fields.iter().enumerate() {
        let focused = form.focus() == FormFocus::Field(index);
        if focused {
            focus_line = rows.len();
        }
        let gutter = if focused { FOCUS_GUTTER } else { EMPTY_GUTTER };
        let requirement = if field.required {
            " *"
        } else {
            optional_marker.as_str()
        };
        let label = format!("{}{}", field.label, requirement);
        let label_style = Style::default()
            .fg(if focused {
                theme.text_strong
            } else {
                theme.text
            })
            .add_modifier(if focused {
                Modifier::BOLD
            } else {
                Modifier::empty()
            });
        let label_width_used = display_width(&label);
        let (mut spans, control_start) = if label_width_used > label_width {
            for wrapped in wrap_line(&label, width.saturating_sub(display_width(gutter)).max(1)) {
                rows.push(padded_row(
                    vec![
                        Span::styled(
                            gutter,
                            if focused {
                                Style::default()
                                    .fg(theme.accent)
                                    .add_modifier(Modifier::BOLD)
                            } else {
                                Style::default()
                            },
                        ),
                        Span::styled(wrapped, label_style),
                    ],
                    focused,
                    width,
                    theme,
                ));
            }
            (vec![Span::raw(EMPTY_GUTTER)], display_width(EMPTY_GUTTER))
        } else {
            let label_padding = label_width.saturating_sub(label_width_used) + 2;
            let row_spans = vec![
                Span::styled(
                    gutter,
                    if focused {
                        Style::default()
                            .fg(theme.accent)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default()
                    },
                ),
                Span::styled(label, label_style),
                Span::raw(" ".repeat(label_padding)),
            ];
            let start = display_width(gutter) + label_width_used + label_padding;
            (row_spans, start)
        };
        let mut column = control_start;
        targets.push((
            rows.len(),
            0,
            control_start.max(column),
            HitTarget::FormField(index),
        ));
        match (&field.control, form.states().get(index)) {
            (FormControl::Text { masked }, Some(FormFieldState::Text { editor })) => {
                let placeholder = field
                    .placeholder
                    .as_deref()
                    .or(field.default.as_deref())
                    .map(|value| tr_replace(FORM_DEFAULT, &[("%{value}", value)]));
                let remaining = width.saturating_sub(control_start + 1).max(8);
                if focused {
                    let input = render_input_line(
                        "",
                        placeholder.as_deref(),
                        editor,
                        *masked,
                        remaining,
                        theme,
                    );
                    column += input
                        .spans
                        .iter()
                        .map(|span| display_width(span.content.as_ref()))
                        .sum::<usize>();
                    spans.extend(input.spans);
                } else {
                    let text = editor.text();
                    let (shown, style) = if text.is_empty() {
                        (
                            placeholder.unwrap_or_default(),
                            Style::default().fg(theme.text_faint),
                        )
                    } else if *masked {
                        (
                            format!(
                                "{}  {}",
                                "•".repeat(text.chars().count()),
                                tr_replace(
                                    CHARS_COUNT,
                                    &[("%{count}", text.chars().count().to_string().as_str())],
                                )
                            ),
                            Style::default().fg(theme.text),
                        )
                    } else {
                        (text, Style::default().fg(theme.text))
                    };
                    column += display_width(&shown);
                    spans.push(Span::styled(shown, style));
                }
            }
            (FormControl::Choice { options }, Some(FormFieldState::Choice { selected })) => {
                let option_refs: Vec<&str> =
                    options.iter().map(|option| option.label.as_str()).collect();
                let rendered = render_segmented_with_hits(&option_refs, *selected, focused, theme);
                for (start, end, option) in &rendered.ranges {
                    targets.push((
                        rows.len(),
                        column + start,
                        column + end,
                        HitTarget::FormChoiceOption {
                            field: index,
                            option: *option,
                        },
                    ));
                }
                column += rendered
                    .spans
                    .iter()
                    .map(|span| display_width(span.content.as_ref()))
                    .sum::<usize>();
                spans.extend(rendered.spans);
            }
            (
                FormControl::MultiToggle { options },
                Some(FormFieldState::MultiToggle { enabled, cursor }),
            ) => {
                for (option_index, option) in options.iter().enumerate() {
                    if option_index > 0 {
                        spans.push(Span::raw("  "));
                        column += 2;
                    }
                    let checked = enabled.get(option_index).copied().unwrap_or(false);
                    let box_text = if checked { CHECK_DONE } else { CHECK_TODO };
                    let text = format!("{box_text} {option}");
                    let start = column;
                    let mut style = if checked {
                        Style::default().fg(theme.accent)
                    } else {
                        Style::default().fg(theme.text_muted)
                    };
                    if focused && *cursor == option_index {
                        style = style.add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
                    }
                    column += display_width(&text);
                    spans.push(Span::styled(text, style));
                    targets.push((
                        rows.len(),
                        start,
                        column,
                        HitTarget::FormToggleOption {
                            field: index,
                            option: option_index,
                        },
                    ));
                }
            }
            _ => {}
        }
        rows.push(padded_row(spans, focused, width, theme));

        if let Some(error) = form
            .errors()
            .iter()
            .find(|error| error.field_id == field.id)
        {
            rows.push(Line::from(vec![
                Span::raw(" ".repeat(control_start)),
                Span::styled(
                    tr_replace(FORM_FIX_TO_CONTINUE, &[("%{error}", &error.message)]),
                    Style::default().fg(theme.error),
                ),
            ]));
        } else if let Some(help) = field.help.as_ref().filter(|help| !help.trim().is_empty()) {
            rows.push(Line::from(vec![
                Span::raw(" ".repeat(control_start)),
                Span::styled(help.clone(), Style::default().fg(theme.text_faint)),
            ]));
        }
    }

    rows.push(Line::default());
    let footer_line = rows.len();
    if matches!(form.focus(), FormFocus::Submit | FormFocus::Cancel) {
        focus_line = footer_line;
    }
    let submit_text = format!("[ {} ]", form.spec().submit_label);
    let cancel_text = format!("[ {} ]", form.spec().cancel_label);
    let mut spans = vec![Span::raw(EMPTY_GUTTER)];
    let submit_start = display_width(EMPTY_GUTTER);
    spans.push(Span::styled(
        submit_text,
        button_style(form.focus() == FormFocus::Submit, theme),
    ));
    let submit_end = submit_start + display_width(&format!("[ {} ]", form.spec().submit_label));
    spans.push(Span::raw("        "));
    let cancel_start = submit_end + 8;
    spans.push(Span::styled(
        cancel_text,
        button_style(form.focus() == FormFocus::Cancel, theme),
    ));
    let cancel_end = cancel_start + display_width(&format!("[ {} ]", form.spec().cancel_label));
    targets.push((footer_line, submit_start, submit_end, HitTarget::FormSubmit));
    targets.push((footer_line, cancel_start, cancel_end, HitTarget::FormCancel));
    rows.push(padded_row(spans, false, width, theme));

    let total_rows = rows.len();
    let viewport = inner.height as usize;
    let max_scroll = total_rows.saturating_sub(viewport);
    let scroll = focus_line
        .saturating_add(1)
        .saturating_sub(viewport)
        .min(max_scroll);
    let end = (scroll + viewport).min(total_rows);
    let visible = rows[scroll..end].to_vec();
    frame.render_widget(
        Paragraph::new(visible),
        Rect::new(inner.x, inner.y, inner.width, inner.height),
    );

    for (line_index, start, end, target) in targets {
        if line_index < scroll || line_index >= scroll + viewport {
            continue;
        }
        let row = inner.y + u16::try_from(line_index - scroll).unwrap_or(0);
        let clipped_end = end.min(width);
        let clipped_start = start.min(clipped_end);
        hit_map.push_target(
            Rect::new(
                inner.x + u16::try_from(clipped_start).unwrap_or(0),
                row,
                u16::try_from(clipped_end.saturating_sub(clipped_start)).unwrap_or(0),
                1,
            ),
            target,
        );
    }

    FormRenderMetrics {
        content_area: inner,
        scroll,
        total_rows,
    }
}

fn padded_row(
    mut spans: Vec<Span<'static>>,
    focused: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    if focused && theme.row_focus_bg != Color::Reset {
        for span in &mut spans {
            span.style = span.style.bg(theme.row_focus_bg);
        }
    }
    let used: usize = spans
        .iter()
        .map(|span| display_width(span.content.as_ref()))
        .sum();
    if used < width {
        let style = if focused && theme.row_focus_bg != Color::Reset {
            Style::default().bg(theme.row_focus_bg)
        } else {
            Style::default()
        };
        spans.push(Span::styled(" ".repeat(width - used), style));
    }
    Line::from(spans)
}

fn button_style(focused: bool, theme: &Theme) -> Style {
    if focused {
        Style::default()
            .fg(theme.pill_active_fg)
            .bg(theme.pill_active_bg)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default()
            .fg(theme.text_strong)
            .add_modifier(Modifier::BOLD)
    }
}
