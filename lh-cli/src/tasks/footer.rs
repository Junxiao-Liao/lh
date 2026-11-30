#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FooterState {
    pub focused: bool,
    pub selection: usize,
    pub scroll_offset: Option<usize>,
}

impl FooterState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn enter(&mut self, task_count: usize) -> bool {
        if task_count == 0 {
            return false;
        }
        self.focused = true;
        self.selection = self.selection.min(task_count - 1);
        self.scroll_offset = None;
        true
    }

    pub fn move_down(&mut self, task_count: usize) {
        self.scroll_offset = None;
        if self.focused && self.selection + 1 < task_count {
            self.selection += 1;
        }
    }

    pub fn move_up(&mut self) -> bool {
        if !self.focused {
            return false;
        }
        self.scroll_offset = None;
        if self.selection == 0 {
            self.focused = false;
            return true;
        }
        self.selection -= 1;
        false
    }

    pub fn exit(&mut self) {
        self.focused = false;
    }

    pub fn clamp(&mut self, task_count: usize) {
        if task_count == 0 {
            self.focused = false;
            self.selection = 0;
        } else if self.selection >= task_count {
            self.selection = task_count - 1;
        }
        if let Some(offset) = self.scroll_offset {
            self.scroll_offset = Some(offset.min(task_count.saturating_sub(1)));
        }
    }
}
