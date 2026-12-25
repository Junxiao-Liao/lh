use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{
    composer::{Editor, inline_view},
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
    let view = inline_view(editor, masked, width, display_width(prefix));
    let (before, from_cursor) = view.characters.split_at(view.cursor);
    let before: String = before.iter().collect();
    let hint = placeholder
        .filter(|_| editor.is_empty())
        .unwrap_or_default();
    let mut from_cursor = from_cursor.iter().copied().chain(hint.chars());
    let under_cursor = from_cursor.next().unwrap_or(' ');
    let after: String = from_cursor.collect();
    let after_color = if hint.is_empty() {
        theme.text_strong
    } else {
        theme.text_faint
    };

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
    spans.push(Span::styled(under_cursor.to_string(), reversed));
    if !after.is_empty() {
        spans.push(Span::styled(after, Style::default().fg(after_color)));
    }
    let length = editor.text().chars().count();
    if masked && length > 0 {
        spans.push(Span::styled(
            format!(
                "  {}",
                crate::ui::tr_replace(
                    crate::ui::strings::CHARS_COUNT,
                    &[("%{count}", length.to_string().as_str())],
                )
            ),
            Style::default().fg(theme.text_faint),
        ));
    }
    Line::from(spans)
}
