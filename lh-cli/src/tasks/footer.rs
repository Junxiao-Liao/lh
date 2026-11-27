#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FooterState {
    pub focused: bool,
    pub selection: usize,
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
        true
    }

    pub fn move_down(&mut self, task_count: usize) {
        if self.focused && self.selection + 1 < task_count {
            self.selection += 1;
        }
    }

    pub fn move_up(&mut self) -> bool {
        if !self.focused {
            return false;
        }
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
    }
}
