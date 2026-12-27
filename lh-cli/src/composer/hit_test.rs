use super::{editor::Editor, inline_view::inline_view, paste_pills::PastePills};

pub fn composer_cursor_at(
    editor: &Editor,
    width: usize,
    scroll_top: usize,
    rel_row: usize,
    rel_col: usize,
) -> (usize, usize) {
    let body_width = width.saturating_sub(2).max(1);
    let target_visual_row = scroll_top + rel_row;
    let body_col = rel_col.saturating_sub(2);
    let mut visual_row = 0usize;
    let mut last_pos = (0usize, 0usize);

    for (line_idx, text) in editor.lines().iter().enumerate() {
        let chunks = wrap_chars(text, body_width, editor.pills());
        let mut char_start = 0usize;
        for chunk in &chunks {
            let local_offset = col_to_char_offset(chunk, body_col, editor.pills());
            let pos = (line_idx, char_start + local_offset);
            if visual_row == target_visual_row {
                return pos;
            }
            last_pos = pos;
            visual_row += 1;
            char_start += chunk.len();
        }
    }
    last_pos
}

pub fn inline_cursor_at(
    editor: &Editor,
    masked: bool,
    width: usize,
    prefix_cols: usize,
    rel_col: usize,
) -> usize {
    let view = inline_view(editor, masked, width, prefix_cols);
    let body_col = rel_col.saturating_sub(prefix_cols);
    view.first + col_to_char_offset(&view.characters, body_col, editor.pills())
}

fn col_to_char_offset(chars: &[char], target_col: usize, pills: &PastePills) -> usize {
    let mut used = 0usize;
    for (idx, ch) in chars.iter().enumerate() {
        let cw = pills.width_of(*ch).max(1);
        if target_col < used + cw.div_ceil(2) {
            return idx;
        }
        used += cw;
    }
    chars.len()
}

pub(super) fn wrap_chars(text: &str, body_width: usize, pills: &PastePills) -> Vec<Vec<char>> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return vec![Vec::new()];
    }
    let mut chunks = Vec::new();
    let mut current = Vec::new();
    let mut used = 0usize;
    for ch in chars {
        let cw = pills.width_of(ch).max(1);
        if used + cw > body_width && !current.is_empty() {
            chunks.push(std::mem::take(&mut current));
            used = 0;
        }
        current.push(ch);
        used += cw;
    }
    chunks.push(current);
    chunks
}
