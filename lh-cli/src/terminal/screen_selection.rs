use ratatui::{buffer::Buffer, layout::Rect, style::Modifier};
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenSelection {
    pub anchor_row: u16,
    pub anchor_col: u16,
    pub focus_row: u16,
    pub focus_col: u16,
    pub dragging: bool,
    pub bounds: Rect,
}

impl ScreenSelection {
    pub fn start(row: u16, col: u16, bounds: Rect) -> Self {
        let mut selection = Self {
            anchor_row: row,
            anchor_col: col,
            focus_row: row,
            focus_col: col,
            dragging: true,
            bounds,
        };
        let (row, col) = selection.clamped(row, col);
        selection.anchor_row = row;
        selection.anchor_col = col;
        selection.focus_row = row;
        selection.focus_col = col;
        selection
    }

    fn clamped(&self, row: u16, col: u16) -> (u16, u16) {
        if self.bounds.is_empty() {
            return (row, col);
        }
        let max_row = self.bounds.bottom().saturating_sub(1);
        let max_col = self.bounds.right().saturating_sub(1);
        (
            row.clamp(self.bounds.y, max_row),
            col.clamp(self.bounds.x, max_col),
        )
    }

    pub fn update(&mut self, row: u16, col: u16) {
        let (row, col) = self.clamped(row, col);
        self.focus_row = row;
        self.focus_col = col;
    }

    pub fn finish(&mut self, row: u16, col: u16) {
        let (row, col) = self.clamped(row, col);
        self.focus_row = row;
        self.focus_col = col;
        self.dragging = false;
    }

    pub fn is_non_empty(&self) -> bool {
        self.anchor_row != self.focus_row || self.anchor_col != self.focus_col
    }

    pub fn ordered(&self) -> ((u16, u16), (u16, u16)) {
        if (self.anchor_row, self.anchor_col) <= (self.focus_row, self.focus_col) {
            (
                (self.anchor_row, self.anchor_col),
                (self.focus_row, self.focus_col),
            )
        } else {
            (
                (self.focus_row, self.focus_col),
                (self.anchor_row, self.anchor_col),
            )
        }
    }
}

struct SelectionRange {
    row_from: u16,
    row_to: u16,
    start_row: u16,
    start_col: u16,
    end_row: u16,
    end_col: u16,
    min_col: u16,
    max_col: u16,
}

fn selection_range(selection: &ScreenSelection, buffer_area: Rect) -> Option<SelectionRange> {
    if !selection.is_non_empty() {
        return None;
    }
    let area = selection.bounds.intersection(buffer_area);
    if area.is_empty() {
        return None;
    }
    let ((start_row, start_col), (end_row, end_col)) = selection.ordered();
    let min_row = area.y;
    let max_row = area.bottom().saturating_sub(1);
    let min_col = area.x;
    let max_col = area.right().saturating_sub(1);
    let row_from = start_row.clamp(min_row, max_row);
    let row_to = end_row.clamp(min_row, max_row);
    if row_from > row_to {
        return None;
    }
    Some(SelectionRange {
        row_from,
        row_to,
        start_row,
        start_col,
        end_row,
        end_col,
        min_col,
        max_col,
    })
}

impl SelectionRange {
    fn columns(&self, row: u16) -> (u16, u16) {
        let from = if row == self.start_row {
            self.start_col.clamp(self.min_col, self.max_col)
        } else {
            self.min_col
        };
        let to = if row == self.end_row {
            self.end_col.clamp(self.min_col, self.max_col)
        } else {
            self.max_col
        };
        (from, to)
    }
}

pub fn apply_screen_highlight(buffer: &mut Buffer, selection: Option<&ScreenSelection>) {
    let Some(selection) = selection else {
        return;
    };
    let Some(range) = selection_range(selection, buffer.area) else {
        return;
    };
    for row in range.row_from..=range.row_to {
        let (col_from, col_to) = range.columns(row);
        for col in col_from..=col_to {
            if let Some(cell) = buffer.cell_mut((col, row)) {
                cell.modifier.toggle(Modifier::REVERSED);
            }
        }
    }
}

pub fn extract_screen_text(buffer: &Buffer, selection: &ScreenSelection) -> Option<String> {
    let range = selection_range(selection, buffer.area)?;
    let mut rows = Vec::with_capacity((range.row_to - range.row_from + 1) as usize);
    for row in range.row_from..=range.row_to {
        let (col_from, col_to) = range.columns(row);
        let mut line = String::new();
        let mut skip_cols = 0usize;
        for col in col_from..=col_to {
            if skip_cols > 0 {
                skip_cols -= 1;
                continue;
            }
            if let Some(cell) = buffer.cell((col, row)) {
                let sym = cell.symbol();
                if !sym.is_empty() {
                    skip_cols = UnicodeWidthStr::width(sym).saturating_sub(1);
                    line.push_str(sym);
                }
            }
        }
        rows.push(line.trim_end().to_owned());
    }
    let joined = rows.join("\n");
    if joined.trim().is_empty() {
        None
    } else {
        Some(joined)
    }
}
