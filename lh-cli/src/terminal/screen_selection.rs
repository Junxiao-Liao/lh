use ratatui::{buffer::Buffer, style::Modifier};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenSelection {
    pub anchor_row: u16,
    pub anchor_col: u16,
    pub focus_row: u16,
    pub focus_col: u16,
    pub dragging: bool,
}

impl ScreenSelection {
    pub fn start(row: u16, col: u16) -> Self {
        Self {
            anchor_row: row,
            anchor_col: col,
            focus_row: row,
            focus_col: col,
            dragging: true,
        }
    }

    pub fn update(&mut self, row: u16, col: u16) {
        self.focus_row = row;
        self.focus_col = col;
    }

    pub fn finish(&mut self, row: u16, col: u16) {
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

pub fn apply_screen_highlight(buffer: &mut Buffer, selection: Option<&ScreenSelection>) {
    let Some(sel) = selection.filter(|s| s.is_non_empty()) else {
        return;
    };
    let area = buffer.area;
    if area.width == 0 || area.height == 0 {
        return;
    }
    let ((start_row, start_col), (end_row, end_col)) = sel.ordered();
    let max_row = area.y + area.height - 1;
    let max_col = area.x + area.width - 1;
    let r_from = start_row.clamp(area.y, max_row);
    let r_to = end_row.clamp(area.y, max_row);
    for row in r_from..=r_to {
        let c_from = if row == r_from {
            start_col.clamp(area.x, max_col)
        } else {
            area.x
        };
        let c_to = if row == r_to {
            end_col.clamp(area.x, max_col)
        } else {
            max_col
        };
        for col in c_from..=c_to {
            if let Some(cell) = buffer.cell_mut((col, row)) {
                cell.modifier.insert(Modifier::REVERSED);
            }
        }
    }
}

pub fn extract_screen_text(buffer: &Buffer, selection: &ScreenSelection) -> Option<String> {
    if !selection.is_non_empty() {
        return None;
    }
    let area = buffer.area;
    if area.width == 0 || area.height == 0 {
        return None;
    }
    let ((start_row, start_col), (end_row, end_col)) = selection.ordered();
    let max_row = area.y + area.height - 1;
    let max_col = area.x + area.width - 1;
    let r_from = start_row.clamp(area.y, max_row);
    let r_to = end_row.clamp(area.y, max_row);
    let mut rows = Vec::with_capacity((r_to - r_from + 1) as usize);
    for row in r_from..=r_to {
        let c_from = if row == r_from {
            start_col.clamp(area.x, max_col)
        } else {
            area.x
        };
        let c_to = if row == r_to {
            end_col.clamp(area.x, max_col)
        } else {
            max_col
        };
        let mut line = String::new();
        for col in c_from..=c_to {
            if let Some(cell) = buffer.cell((col, row)) {
                let sym = cell.symbol();
                if !sym.is_empty() {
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
