use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::ui::{
    FormControl, FormDialog, FormFieldSpec, FormFieldState, FormFocus, HitMap, HitTarget,
    PanelSpec, PanelTone, RenderedSegmented, ScrollbarState, fill_focused_row, filled_style,
    glyphs::{CHECK_DONE, CHECK_TODO, EMPTY_GUTTER, FOCUS_GUTTER},
    lay_out_segments, render_input_line, render_panel, render_scrollbar, render_segmented_rows,
    strings::{CHARS_COUNT, FORM_DEFAULT, FORM_OPTIONAL},
    tr, tr_replace,
};
use crate::{composer::Editor, theme::Theme, transcript::display_width, ui::wrap_line};

pub fn render_form_dialog(
    frame: &mut Frame<'_>,
    area: Rect,
    form: &FormDialog,
    theme: &Theme,
    hit_map: &mut HitMap,
) {
    if area.width == 0 || area.height == 0 {
        return;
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
        return;
    }
    hit_map.push_selection_region(inner);

    let width = inner.width as usize;
    let optional_marker = tr(FORM_OPTIONAL);
    let label_width = form
        .spec()
        .fields
        .iter()
        .map(|field| {
            display_width(&field.label) + display_width(requirement_mark(field, &optional_marker))
        })
        .max()
        .unwrap_or(12)
        .min((width / 2).max(12));
    let mut ctx = FormRowContext {
        rows: Vec::new(),
        targets: Vec::new(),
        focus_line: 0,
        width,
        label_width,
        optional_marker: &optional_marker,
    };
    for (index, field) in form.spec().fields.iter().enumerate() {
        push_form_field(&mut ctx, index, field, form, theme);
    }
    push_form_buttons(&mut ctx, form, theme);

    let total_rows = ctx.rows.len();
    let viewport = inner.height as usize;
    let max_scroll = total_rows.saturating_sub(viewport);
    let scroll = ctx
        .focus_line
        .saturating_add(1)
        .saturating_sub(viewport)
        .min(max_scroll);
    let end = (scroll + viewport).min(total_rows);
    if let Some(visible) = ctx.rows.get(scroll..end) {
        frame.render_widget(
            Paragraph::new(visible.to_vec()),
            Rect::new(inner.x, inner.y, inner.width, inner.height),
        );
    }
    for (line_index, start, end, target) in ctx.targets {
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
    render_scrollbar(
        frame,
        inner,
        ScrollbarState {
            total_items: total_rows,
            viewport_items: viewport,
            offset: scroll,
        },
        theme,
        false,
    );
}

fn requirement_mark<'a>(field: &FormFieldSpec, optional: &'a str) -> &'a str {
    match field.control {
        FormControl::Text { .. } if field.required => " *",
        FormControl::Text { .. } => optional,
        FormControl::Choice { .. } | FormControl::MultiToggle { .. } => "",
    }
}

struct FormRowContext<'a> {
    rows: Vec<Line<'static>>,
    targets: Vec<(usize, usize, usize, HitTarget)>,
    focus_line: usize,
    width: usize,
    label_width: usize,
    optional_marker: &'a str,
}

fn push_form_field(
    ctx: &mut FormRowContext<'_>,
    index: usize,
    field: &FormFieldSpec,
    form: &FormDialog,
    theme: &Theme,
) {
    let focused = form.focus() == FormFocus::Field(index);
    let gutter = if focused { FOCUS_GUTTER } else { EMPTY_GUTTER };
    let gutter_style = if focused {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default()
    };
    let label = format!(
        "{}{}",
        field.label,
        requirement_mark(field, ctx.optional_marker)
    );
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
    let (mut spans, control_start) = if label_width_used > ctx.label_width {
        for wrapped in wrap_line(
            &label,
            ctx.width.saturating_sub(display_width(gutter)).max(1),
        ) {
            ctx.rows.push(padded_row(
                vec![
                    Span::styled(gutter, gutter_style),
                    Span::styled(wrapped, label_style),
                ],
                focused,
                ctx.width,
                theme,
            ));
        }
        (vec![Span::raw(EMPTY_GUTTER)], display_width(EMPTY_GUTTER))
    } else {
        let label_padding = ctx.label_width.saturating_sub(label_width_used) + 2;
        let row_spans = vec![
            Span::styled(gutter, gutter_style),
            Span::styled(label, label_style),
            Span::raw(" ".repeat(label_padding)),
        ];
        (
            row_spans,
            display_width(gutter) + label_width_used + label_padding,
        )
    };
    ctx.targets.push((
        ctx.rows.len(),
        0,
        control_start,
        HitTarget::FormField(index),
    ));
    let control_width = ctx.width.saturating_sub(control_start + 1).max(8);
    let control = ControlDrawSpec {
        index,
        field,
        state: form.states().get(index),
        focused,
        width: control_width,
    };
    for row in field_control_rows(&control, theme) {
        let line = ctx.rows.len();
        ctx.targets
            .extend(row.targets.into_iter().map(|(start, end, target)| {
                (line, control_start + start, control_start + end, target)
            }));
        spans.extend(row.spans);
        ctx.rows.push(padded_row(spans, focused, ctx.width, theme));
        spans = vec![Span::raw(" ".repeat(control_start))];
    }
    if let Some(error) = form
        .errors()
        .iter()
        .find(|error| error.field_id == field.id)
    {
        push_field_note(ctx, &error.message, control_start, theme.error);
    } else if let Some(help) = &field.help {
        push_field_note(ctx, help, control_start, theme.text_faint);
    }
    if focused {
        ctx.focus_line = ctx.rows.len().saturating_sub(1);
    }
}

fn push_field_note(ctx: &mut FormRowContext<'_>, note: &str, start: usize, color: Color) {
    let width = ctx.width.saturating_sub(start + 1).max(1);
    ctx.rows
        .extend(wrap_line(note, width).into_iter().map(|part| {
            Line::from(vec![
                Span::raw(" ".repeat(start)),
                Span::styled(part, Style::default().fg(color)),
            ])
        }));
}

struct ControlDrawSpec<'a> {
    index: usize,
    field: &'a FormFieldSpec,
    state: Option<&'a FormFieldState>,
    focused: bool,
    width: usize,
}

#[derive(Default)]
struct ControlRow {
    spans: Vec<Span<'static>>,
    targets: Vec<(usize, usize, HitTarget)>,
}

fn field_control_rows(spec: &ControlDrawSpec<'_>, theme: &Theme) -> Vec<ControlRow> {
    let field = spec.index;
    match (&spec.field.control, spec.state) {
        (FormControl::Text { masked }, Some(FormFieldState::Text { editor })) => vec![ControlRow {
            spans: text_control(spec, editor, *masked, theme),
            targets: Vec::new(),
        }],
        (FormControl::Choice { options }, Some(FormFieldState::Choice { selected })) => {
            let labels: Vec<&str> = options.iter().map(|option| option.label.as_str()).collect();
            let rows = render_segmented_rows(&labels, *selected, spec.focused, spec.width, theme);
            control_rows(rows, |option| HitTarget::FormChoiceOption { field, option })
        }
        (
            FormControl::MultiToggle { options },
            Some(FormFieldState::MultiToggle { enabled, cursor }),
        ) => {
            let toggles = options.iter().enumerate().map(|(index, option)| {
                let checked = enabled.get(index).copied().unwrap_or(false);
                toggle_span(option, checked, spec.focused && *cursor == index, theme)
            });
            let rows = lay_out_segments(toggles, spec.width);
            control_rows(rows, |option| HitTarget::FormToggleOption { field, option })
        }
        _ => vec![ControlRow::default()],
    }
}

fn control_rows(
    rows: Vec<RenderedSegmented>,
    target: impl Fn(usize) -> HitTarget,
) -> Vec<ControlRow> {
    rows.into_iter()
        .map(|row| ControlRow {
            spans: row.spans,
            targets: row
                .ranges
                .into_iter()
                .map(|(start, end, option)| (start, end, target(option)))
                .collect(),
        })
        .collect()
}

fn toggle_span(option: &str, checked: bool, under_cursor: bool, theme: &Theme) -> Span<'static> {
    let (mark, color) = if checked {
        (CHECK_DONE, theme.accent)
    } else {
        (CHECK_TODO, theme.text_muted)
    };
    let style = Style::default().fg(color);
    Span::styled(
        format!("{mark} {option}"),
        if under_cursor {
            style.add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else {
            style
        },
    )
}

fn text_control(
    spec: &ControlDrawSpec<'_>,
    editor: &Editor,
    masked: bool,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let placeholder = spec.field.placeholder.clone().or_else(|| {
        let default = spec.field.default.as_deref()?;
        Some(tr_replace(FORM_DEFAULT, &[("%{value}", default)]))
    });
    if spec.focused {
        return render_input_line(
            "",
            placeholder.as_deref(),
            editor,
            masked,
            spec.width,
            theme,
        )
        .spans;
    }
    let text = editor.text();
    let (shown, color) = if text.is_empty() {
        (placeholder.unwrap_or_default(), theme.text_faint)
    } else if masked {
        let count = text.chars().count();
        let shown = format!(
            "{}  {}",
            "•".repeat(count),
            tr_replace(CHARS_COUNT, &[("%{count}", count.to_string().as_str())])
        );
        (shown, theme.text)
    } else {
        (text, theme.text)
    };
    vec![Span::styled(shown, Style::default().fg(color))]
}

fn push_form_buttons(ctx: &mut FormRowContext<'_>, form: &FormDialog, theme: &Theme) {
    ctx.rows.push(Line::default());
    let footer_line = ctx.rows.len();
    if matches!(form.focus(), FormFocus::Submit | FormFocus::Cancel) {
        ctx.focus_line = footer_line;
    }
    let submit_text = format!("[ {} ]", form.spec().submit_label);
    let cancel_text = format!("[ {} ]", form.spec().cancel_label);
    let submit_start = display_width(EMPTY_GUTTER);
    let submit_end = submit_start + display_width(&submit_text);
    let cancel_start = submit_end + 8;
    let cancel_end = cancel_start + display_width(&cancel_text);
    let spans = vec![
        Span::raw(EMPTY_GUTTER),
        Span::styled(
            submit_text,
            button_style(form.focus() == FormFocus::Submit, theme),
        ),
        Span::raw("        "),
        Span::styled(
            cancel_text,
            button_style(form.focus() == FormFocus::Cancel, theme),
        ),
    ];
    ctx.targets
        .push((footer_line, submit_start, submit_end, HitTarget::FormSubmit));
    ctx.targets
        .push((footer_line, cancel_start, cancel_end, HitTarget::FormCancel));
    ctx.rows.push(padded_row(spans, false, ctx.width, theme));
}

fn padded_row(
    spans: Vec<Span<'static>>,
    focused: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    if focused {
        Line::from(fill_focused_row(spans, width, theme))
    } else {
        Line::from(spans)
    }
}

fn button_style(focused: bool, theme: &Theme) -> Style {
    if focused {
        filled_style(theme)
    } else {
        Style::default()
            .fg(theme.text_strong)
            .add_modifier(Modifier::BOLD)
    }
}
