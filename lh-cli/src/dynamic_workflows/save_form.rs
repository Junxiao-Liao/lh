use crate::{composer::Editor, keymap::Action, search_list::edit_text, terminal::Key};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SaveStep {
    Name,
    Description,
}

pub struct SaveForm {
    name: Editor,
    description: Editor,
    needs_description: bool,
    step: SaveStep,
}

pub(super) enum SaveOutcome {
    Stay,
    Close,
    Save { name: String, description: String },
}

impl SaveForm {
    pub(super) fn new(name: &str, needs_description: bool) -> Self {
        let mut editor = Editor::new();
        editor.set_text(name);
        Self {
            name: editor,
            description: Editor::new(),
            needs_description,
            step: SaveStep::Name,
        }
    }

    pub(super) fn step(&self) -> SaveStep {
        self.step
    }

    pub(super) fn has_next_step(&self) -> bool {
        self.needs_description && self.step == SaveStep::Name
    }

    pub(super) fn editor(&self) -> &Editor {
        match self.step {
            SaveStep::Name => &self.name,
            SaveStep::Description => &self.description,
        }
    }

    pub(super) fn editor_mut(&mut self) -> &mut Editor {
        match self.step {
            SaveStep::Name => &mut self.name,
            SaveStep::Description => &mut self.description,
        }
    }

    pub(super) fn return_to_name(&mut self) {
        self.step = SaveStep::Name;
    }

    pub(super) fn handle_key(&mut self, key: Key, action: Option<Action>) -> SaveOutcome {
        match key {
            Key::Esc if self.step == SaveStep::Name => return SaveOutcome::Close,
            Key::Esc => self.return_to_name(),
            Key::Enter if self.has_next_step() => self.step = SaveStep::Description,
            Key::Enter => {
                return SaveOutcome::Save {
                    name: self.name.text(),
                    description: self.description.text(),
                };
            }
            _ => {
                edit_text(self.editor_mut(), key, action);
            }
        }
        SaveOutcome::Stay
    }
}
