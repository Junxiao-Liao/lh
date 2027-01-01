use super::{editor::Editor, paste_pills::PastePills};

pub(super) const GUTTER_WIDTH: usize = 2;
pub(super) const EOL_CURSOR_WIDTH: usize = 1;

pub(super) struct DrawnRow {
    pub(super) start: (usize, usize),
    pub(super) characters: Vec<char>,
    ends_line: bool,
}

impl DrawnRow {
    pub(super) fn column_of(&self, position: (usize, usize), pills: &PastePills) -> usize {
        let before = position.1.saturating_sub(self.start.1);
        let before = before.min(self.characters.len());
        width_of_all(self.characters.get(..before).unwrap_or_default(), pills)
    }

    pub(super) fn position_nearest_to(&self, column: usize, pills: &PastePills) -> (usize, usize) {
        let offset = offset_nearest_to(&self.characters, column, pills);
        let last_on_this_row = if self.ends_line {
            self.characters.len()
        } else {
            self.characters
                .iter()
                .rposition(|character| pills.width_of(*character) > 0)
                .unwrap_or(0)
        };
        (self.start.0, self.start.1 + offset.min(last_on_this_row))
    }
}

pub(super) fn drawn_rows(editor: &Editor, width: usize) -> Vec<DrawnRow> {
    let text_width = width.saturating_sub(GUTTER_WIDTH + EOL_CURSOR_WIDTH).max(1);
    editor
        .lines()
        .iter()
        .enumerate()
        .flat_map(|(line, text)| rows_of_line(line, text, text_width, editor.pills()))
        .collect()
}

pub(super) fn row_of_position(rows: &[DrawnRow], position: (usize, usize)) -> usize {
    rows.partition_point(|row| row.start <= position)
        .saturating_sub(1)
}

pub(super) fn offset_nearest_to(characters: &[char], column: usize, pills: &PastePills) -> usize {
    characters
        .iter()
        .scan(0, |used, character| {
            let width = pills.width_of(*character);
            let middle = *used + width.div_ceil(2);
            *used += width;
            Some((width, middle))
        })
        .position(|(width, middle)| width > 0 && column < middle)
        .unwrap_or(characters.len())
}

fn width_of_all(characters: &[char], pills: &PastePills) -> usize {
    characters
        .iter()
        .map(|character| pills.width_of(*character))
        .sum()
}

fn split_before_word(
    characters: &mut Vec<char>,
    next: char,
    limit: usize,
    pills: &PastePills,
) -> Vec<char> {
    let word_start = characters
        .iter()
        .rposition(|character| *character == ' ')
        .map(|space| space + 1)
        .filter(|start| {
            let word = characters.get(*start..).unwrap_or_default();
            width_of_all(word, pills) + pills.width_of(next) <= limit
        })
        .unwrap_or(characters.len());
    characters.split_off(word_start)
}

fn rows_of_line(line: usize, text: &str, text_width: usize, pills: &PastePills) -> Vec<DrawnRow> {
    let mut rows = Vec::new();
    let mut row = DrawnRow {
        start: (line, 0),
        characters: Vec::new(),
        ends_line: false,
    };
    let mut used = 0;
    for (offset, character) in text.chars().enumerate() {
        let width = pills.width_of(character);
        let is_too_wide = used + width > text_width && !row.characters.is_empty() && width > 0;
        if is_too_wide {
            let word = if character == ' ' {
                Vec::new()
            } else {
                split_before_word(&mut row.characters, character, text_width, pills)
            };
            used = width_of_all(&word, pills);
            let next = DrawnRow {
                start: (line, offset - word.len()),
                characters: word,
                ends_line: false,
            };
            rows.push(std::mem::replace(&mut row, next));
        }
        row.characters.push(character);
        used += width;
    }
    rows.push(DrawnRow {
        ends_line: true,
        ..row
    });
    rows
}
