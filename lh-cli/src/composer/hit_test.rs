use super::editor::Editor;
use crate::transcript::char_display_width;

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
        let chunks = wrap_chars(text, body_width);
        let mut char_start = 0usize;
        for chunk in &chunks {
            let local_offset = col_to_char_offset(chunk, body_col);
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
    let text = editor.text();
    let chars: Vec<char> = text.chars().collect();
    let cursor = editor.cursor().1.min(chars.len());
    let display_chars: Vec<char> = if masked {
        vec!['•'; chars.len()]
    } else {
        chars
    };
    let max_body = width.saturating_sub(prefix_cols + 2).max(10);
    let view_start = cursor.saturating_sub(max_body.saturating_sub(1));
    let view_end = (view_start + max_body).min(display_chars.len());
    let visible = display_chars.get(view_start..view_end).unwrap_or_default();
    let body_col = rel_col.saturating_sub(prefix_cols);
    view_start + col_to_char_offset(visible, body_col)
}

fn col_to_char_offset(chars: &[char], target_col: usize) -> usize {
    let mut used = 0usize;
    for (idx, ch) in chars.iter().enumerate() {
        let cw = char_display_width(*ch).max(1);
        if target_col < used + cw {
            return idx;
        }
        used += cw;
    }
    chars.len()
}

pub(super) fn wrap_chars(text: &str, body_width: usize) -> Vec<Vec<char>> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return vec![Vec::new()];
    }
    let mut chunks = Vec::new();
    let mut current = Vec::new();
    let mut used = 0usize;
    for ch in chars {
        let cw = char_display_width(ch).max(1);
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
