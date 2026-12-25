use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{
    composer::Editor,
    theme::Theme,
    transcript::display_width,
    ui::{HitMap, OverlayInputMetrics, PanelSpec, PanelTone, render_section_box},
};

#[derive(Clone, Copy)]
pub struct InlineFieldSpec<'a> {
    pub area: Rect,
    pub title: &'a str,
    pub prefix: &'a str,
    pub placeholder: Option<&'a str>,
    pub editor: &'a Editor,
    pub masked: bool,
}

pub fn draw_inline_field(
    frame: &mut Frame<'_>,
    spec: InlineFieldSpec<'_>,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
    let InlineFieldSpec {
        area,
        title,
        prefix,
        placeholder,
        editor,
        masked,
    } = spec;
    if area.width == 0 || area.height == 0 {
        return None;
    }
    let inner = if area.height >= 3 && area.width >= 4 {
        render_section_box(
            frame,
            Rect::new(area.x, area.y, area.width, area.height),
            &PanelSpec {
                title: Some(title),
                badge: None,
                focused: true,
                tone: PanelTone::Accent,
                fill_bg: Some(theme.surface_raised),
            },
            false,
            theme,
        )
        .0
    } else {
        Rect::new(area.x, area.y, area.width, 1)
    };
    if inner.width == 0 || inner.height == 0 {
        return None;
    }
    hit_map.push_selection_region(inner);
    frame.render_widget(
        Paragraph::new(render_input_line(
            prefix,
            placeholder,
            editor,
            masked,
            inner.width as usize,
            theme,
        )),
        Rect::new(inner.x, inner.y, inner.width, 1),
    );
    Some(OverlayInputMetrics {
        row: inner.y,
        start_col: inner.x,
        inner_width: inner.width as usize,
        prefix_cols: display_width(prefix),
        masked,
    })
}

pub fn render_input_line(
    prefix: &str,
    placeholder: Option<&str>,
    editor: &Editor,
    masked: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let text = editor.text();
    let chars: Vec<char> = text.chars().collect();
    let cursor = editor.cursor().1.min(chars.len());
    let display_chars: Vec<char> = if masked {
        vec!['•'; chars.len()]
    } else {
        chars
    };
    let max_body = width.saturating_sub(display_width(prefix) + 2).max(10);
    let view_start = cursor.saturating_sub(max_body.saturating_sub(1));
    let view_end = (view_start + max_body).min(display_chars.len());
    let local_cursor = cursor.saturating_sub(view_start);
    let visible = display_chars.get(view_start..view_end).unwrap_or(&[]);

    let before: String = visible
        .get(..local_cursor.min(visible.len()))
        .unwrap_or(&[])
        .iter()
        .collect();
    let cursor_ch = visible.get(local_cursor).copied().unwrap_or(' ');
    let after: String = visible
        .get(local_cursor + 1..)
        .unwrap_or(&[])
        .iter()
        .collect();

    let mut spans = vec![Span::styled(
        prefix.to_owned(),
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD),
    )];
    let reversed = Style::default()
        .fg(theme.text_strong)
        .add_modifier(Modifier::REVERSED);
    if editor.whole_text_is_selected() {
        spans.push(Span::styled(before, reversed));
        return Line::from(spans);
    }
    if !before.is_empty() {
        spans.push(Span::styled(before, Style::default().fg(theme.text_strong)));
    }
    spans.push(Span::styled(cursor_ch.to_string(), reversed));
    if !after.is_empty() {
        spans.push(Span::styled(after, Style::default().fg(theme.text_strong)));
    }
    if display_chars.is_empty()
        && let Some(placeholder) = placeholder
    {
        spans.push(Span::styled(
            placeholder.to_owned(),
            Style::default().fg(theme.text_faint),
        ));
    }
    if masked && !display_chars.is_empty() {
        spans.push(Span::styled(
            format!(
                "  {}",
                crate::ui::tr_replace(
                    crate::ui::strings::CHARS_COUNT,
                    &[("%{count}", display_chars.len().to_string().as_str())],
                )
            ),
            Style::default().fg(theme.text_faint),
        ));
    }
    Line::from(spans)
}
