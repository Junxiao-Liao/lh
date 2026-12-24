use unicode_segmentation::UnicodeSegmentation;

use super::rendered_line::RenderedLine;
use crate::ui::text::grapheme_display_width;

pub fn trim_copied_edges(text: &str) -> String {
    text.trim().to_owned()
}

pub fn word_selection(rendered: &RenderedLine, column: usize) -> Option<(usize, usize)> {
    if column < rendered.gutter_cols {
        return None;
    }
    let cells = visible_cells(rendered);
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
    let &(_, _, ch) = cells.get(index)?;
    if !is_word_char(ch) {
        let &(start, end, _) = cells.get(index)?;
        return (end > start).then_some((start, end));
    }
    let mut first = index;
    while first > 0
        && cells
            .get(first - 1)
            .is_some_and(|cell| is_word_char(cell.2))
    {
        first -= 1;
    }
    let mut last = index;
    while cells.get(last + 1).is_some_and(|cell| is_word_char(cell.2)) {
        last += 1;
    }
    Some((cells.get(first)?.0, cells.get(last)?.1))
}

pub fn line_selection(rendered: &RenderedLine) -> Option<(usize, usize)> {
    let width = rendered.visible_width();
    (width > 0).then_some((0, width))
}

fn visible_cells(rendered: &RenderedLine) -> Vec<(usize, usize, char)> {
    let mut column = 0;
    let mut cells = Vec::new();
    for span in &rendered.line.spans {
        for grapheme in span.content.graphemes(true) {
            let width = grapheme_display_width(grapheme);
            if width > 0
                && let Some(ch) = grapheme.chars().next()
            {
                cells.push((column, column + width, ch));
            }
            column += width;
        }
    }
    cells
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}
