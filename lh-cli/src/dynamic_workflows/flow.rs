use lh_core::api::dynamic_workflows::{DynamicWorkflowFile, DynamicWorkflowOrigin};

use super::strings;
use crate::{
    composer::Editor,
    keymap::Action,
    search_list::{SearchList, edit_text},
    terminal::Key,
    ui::tr,
};

pub struct DynamicWorkflowArguments {
    pub file: DynamicWorkflowFile,
    pub editor: Editor,
}

pub struct DynamicWorkflowFlow {
    pub files: Vec<DynamicWorkflowFile>,
    pub list: SearchList,
    pub arguments: Option<DynamicWorkflowArguments>,
}

pub enum DynamicWorkflowOutcome {
    Stay,
    Launch {
        file: DynamicWorkflowFile,
        arguments: String,
    },
    Close,
}

impl DynamicWorkflowFlow {
    pub fn new(files: Vec<DynamicWorkflowFile>) -> Self {
        let labels = files
            .iter()
            .map(|file| format!("{} {}", file.name, origin_name(file.origin)))
            .collect();
        Self {
            files,
            list: SearchList::new(labels),
            arguments: None,
        }
    }

    pub fn handle_key(&mut self, key: Key, action: Option<Action>) -> DynamicWorkflowOutcome {
        match (&mut self.arguments, key) {
            (None, Key::Esc) => DynamicWorkflowOutcome::Close,
            (None, Key::Enter) => {
                self.arguments = self
                    .list
                    .selection
                    .selected_index()
                    .and_then(|index| self.files.get(index))
                    .map(|file| DynamicWorkflowArguments {
                        file: file.clone(),
                        editor: Editor::new(),
                    });
                DynamicWorkflowOutcome::Stay
            }
            (None, _) => {
                self.list.handle_key(key, action);
                DynamicWorkflowOutcome::Stay
            }
            (Some(_), Key::Esc) => {
                self.arguments = None;
                DynamicWorkflowOutcome::Stay
            }
            (Some(arguments), Key::Enter) => DynamicWorkflowOutcome::Launch {
                file: arguments.file.clone(),
                arguments: arguments.editor.text(),
            },
            (Some(arguments), _) => {
                edit_text(&mut arguments.editor, key, action);
                DynamicWorkflowOutcome::Stay
            }
        }
    }

    pub fn paste(&mut self, text: &str) {
        match &mut self.arguments {
            Some(arguments) => arguments.editor.insert(text),
            None => self.list.paste(text),
        }
    }

    pub fn active_editor_mut(&mut self) -> &mut Editor {
        match &mut self.arguments {
            Some(arguments) => &mut arguments.editor,
            None => &mut self.list.search,
        }
    }
}

pub(super) fn origin_name(origin: DynamicWorkflowOrigin) -> String {
    tr(match origin {
        DynamicWorkflowOrigin::Project => strings::ORIGIN_PROJECT,
        DynamicWorkflowOrigin::User => strings::ORIGIN_USER,
        DynamicWorkflowOrigin::Model => strings::ORIGIN_BUILTIN,
    })
}
