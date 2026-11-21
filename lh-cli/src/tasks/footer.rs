//! The task footer's pure interaction state: whether the field below the
//! composer holds focus and which active task is selected. The task list
//! itself lives with the session; this file owns only navigation.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FooterState {
    pub focused: bool,
    pub selection: usize,
}

impl FooterState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Down from an empty composer enters the field when a task is active.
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

    /// Up from the first task returns focus to the composer.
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

    /// Keep the selection valid as tasks complete and leave the field.
    pub fn clamp(&mut self, task_count: usize) {
        if task_count == 0 {
            self.focused = false;
            self.selection = 0;
        } else if self.selection >= task_count {
            self.selection = task_count - 1;
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn entering_needs_an_active_task() {
        let mut footer = FooterState::new();
        assert!(!footer.enter(0));
        assert!(!footer.focused);
        assert!(footer.enter(2));
        assert!(footer.focused);
        assert_eq!(footer.selection, 0);
    }

    #[test]
    fn down_moves_within_the_field_and_up_from_the_first_exits() {
        let mut footer = FooterState::new();
        footer.enter(3);
        footer.move_down(3);
        footer.move_down(3);
        assert_eq!(footer.selection, 2);
        footer.move_down(3);
        assert_eq!(footer.selection, 2);
        assert!(!footer.move_up());
        assert_eq!(footer.selection, 1);
        assert!(!footer.move_up());
        assert_eq!(footer.selection, 0);
        assert!(footer.move_up());
        assert!(!footer.focused);
    }

    #[test]
    fn completing_tasks_clamps_the_selection() {
        let mut footer = FooterState::new();
        footer.enter(3);
        footer.move_down(3);
        footer.move_down(3);
        footer.clamp(1);
        assert_eq!(footer.selection, 0);
        assert!(footer.focused);
        footer.clamp(0);
        assert!(!footer.focused);
    }
}