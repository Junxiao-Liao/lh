use super::rendered_line::RenderedLine;
use crate::ui::text::char_display_width;

pub fn trim_copied_edges(text: &str) -> String {
    text.trim().to_owned()
}

pub fn word_selection(rendered: &RenderedLine, column: usize) -> Option<(usize, usize)> {
    if column < rendered.gutter_cols {
        return None;
    }
    let text = visible_text(rendered);
    if text.is_empty() {
        return None;
    }
    let cells = visible_cells(&text);
    let index = cells
        .iter()
        .position(|(start, end, _)| column >= *start && column < *end)
        .or_else(|| {
            column.checked_sub(1).and_then(|previous| {
                cells
                    .iter()
                    .position(|(start, end, _)| previous >= *start && previous < *end)
            })
        })?;
    let (_, _, ch) = cells[index];
    if !is_word_char(ch) {
        let (start, end, _) = cells[index];
        return (end > start).then_some((start, end));
    }
    let mut first = index;
    while first > 0 && is_word_char(cells[first - 1].2) {
        first -= 1;
    }
    let mut last = index;
    while last + 1 < cells.len() && is_word_char(cells[last + 1].2) {
        last += 1;
    }
    Some((cells[first].0, cells[last].1))
}

pub fn line_selection(rendered: &RenderedLine) -> Option<(usize, usize)> {
    let width = rendered.visible_width();
    (width > 0).then_some((0, width))
}

fn visible_text(rendered: &RenderedLine) -> String {
    rendered
        .line
        .spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

fn visible_cells(text: &str) -> Vec<(usize, usize, char)> {
    let mut column = 0usize;
    let mut cells = Vec::new();
    for ch in text.chars() {
        let width = char_display_width(ch);
        if width > 0 {
            cells.push((column, column + width, ch));
        }
        column += width;
    }
    cells
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}
