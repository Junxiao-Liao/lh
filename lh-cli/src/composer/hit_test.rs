use super::{
    drawn_rows::{GUTTER_WIDTH, drawn_rows, offset_nearest_to},
    editor::Editor,
    inline_view::inline_view,
};

pub fn composer_cursor_at(
    editor: &Editor,
    width: usize,
    scroll_top: usize,
    rel_row: usize,
    rel_col: usize,
) -> (usize, usize) {
    let rows = drawn_rows(editor, width);
    rows.get(scroll_top + rel_row)
        .or_else(|| rows.last())
        .map_or((0, 0), |row| {
            row.position_nearest_to(rel_col.saturating_sub(GUTTER_WIDTH), editor.pills())
        })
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
    view.first + offset_nearest_to(&view.characters, body_col, editor.pills())
}
