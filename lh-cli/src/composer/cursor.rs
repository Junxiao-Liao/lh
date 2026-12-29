use super::{
    drawn_rows::{drawn_rows, row_of_position},
    editor::Editor,
};

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Cursor {
    pub(super) position: (usize, usize),
    pub(super) wanted_column: Option<usize>,
}

impl From<(usize, usize)> for Cursor {
    fn from(position: (usize, usize)) -> Self {
        Self {
            position,
            wanted_column: None,
        }
    }
}

impl Editor {
    pub fn move_up(&mut self, width: usize) -> bool {
        self.move_to_row(width, |row| row.checked_sub(1))
    }

    pub fn move_down(&mut self, width: usize) -> bool {
        self.move_to_row(width, |row| row.checked_add(1))
    }

    pub fn is_on_last_row(&self, width: usize) -> bool {
        let rows = drawn_rows(self, width);
        row_of_position(&rows, self.cursor.position) + 1 == rows.len()
    }

    fn move_to_row(&mut self, width: usize, target: impl FnOnce(usize) -> Option<usize>) -> bool {
        let rows = drawn_rows(self, width);
        let Cursor {
            position,
            wanted_column,
        } = self.cursor;
        let current = row_of_position(&rows, position);
        let Some((from, to)) = rows
            .get(current)
            .zip(target(current).and_then(|row| rows.get(row)))
        else {
            return false;
        };
        let column = wanted_column.unwrap_or_else(|| from.column_of(position, self.pills()));
        self.cursor = Cursor {
            position: to.position_nearest_to(column, self.pills()),
            wanted_column: Some(column),
        };
        true
    }
}
