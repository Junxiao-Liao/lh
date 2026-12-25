use super::editor::Editor;
use crate::transcript::char_display_width;

const SMALLEST_ROOM: usize = 10;
const CURSOR_AND_MARGIN: usize = 2;

pub struct InlineView {
    pub first: usize,
    pub characters: Vec<char>,
    pub cursor: usize,
}

pub fn inline_view(
    editor: &Editor,
    masked: bool,
    width: usize,
    prefix_columns: usize,
) -> InlineView {
    let room = width
        .saturating_sub(prefix_columns + CURSOR_AND_MARGIN)
        .max(SMALLEST_ROOM);
    let text: Vec<char> = editor
        .text()
        .chars()
        .map(|character| if masked { '•' } else { character })
        .collect();
    let cursor = editor.cursor().1.min(text.len());
    let (before, after) = text.split_at(cursor);
    let under_cursor = after.first().copied().map_or(1, char_display_width).max(1);
    let shown_before = fitting(before.iter().rev(), room.saturating_sub(under_cursor));
    let used: usize = before
        .iter()
        .rev()
        .take(shown_before)
        .copied()
        .map(char_display_width)
        .sum();
    let shown_after = fitting(after.iter(), room.saturating_sub(used));
    let first = cursor - shown_before;
    InlineView {
        first,
        characters: text
            .into_iter()
            .skip(first)
            .take(shown_before + shown_after)
            .collect(),
        cursor: shown_before,
    }
}

fn fitting<'a>(characters: impl Iterator<Item = &'a char>, room: usize) -> usize {
    characters
        .scan(0, |used, character| {
            *used += char_display_width(*character);
            Some(*used)
        })
        .take_while(|used| *used <= room)
        .count()
}
