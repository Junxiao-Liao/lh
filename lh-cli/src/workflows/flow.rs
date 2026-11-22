//! The `/workflow` flow: pick a discovered workflow, then write its free-form
//! arguments. Project workflows pass the one-time trust decision at launch.

use lh_core::WorkflowFile;

use crate::{composer::Editor, selection::Selection};

pub enum WorkflowStage {
    SelectWorkflow {
        selection: Selection,
        files: Vec<WorkflowFile>,
    },
    EnterArguments {
        file: WorkflowFile,
        editor: Editor,
    },
}

pub struct WorkflowFlow {
    pub stage: WorkflowStage,
    pub message: Option<String>,
}

pub enum WorkflowOutcome {
    None,
    Launch { file: WorkflowFile, arguments: String },
    Close,
}

impl WorkflowFlow {
    pub fn new(files: Vec<WorkflowFile>) -> Self {
        let labels: Vec<String> = files
            .iter()
            .map(|file| format!("{} ({})", file.name, file.origin.as_str()))
            .collect();
        Self {
            stage: WorkflowStage::SelectWorkflow {
                selection: Selection::new(labels),
                files,
            },
            message: None,
        }
    }

    pub fn move_up(&mut self) {
        if let WorkflowStage::SelectWorkflow { selection, .. } = &mut self.stage {
            selection.move_up();
        }
    }

    pub fn move_down(&mut self) {
        if let WorkflowStage::SelectWorkflow { selection, .. } = &mut self.stage {
            selection.move_down();
        }
    }

    pub fn input(&mut self, text: &str) {
        if let WorkflowStage::EnterArguments { editor, .. } = &mut self.stage {
            editor.insert(text);
        }
    }

    pub fn backspace(&mut self) {
        if let WorkflowStage::EnterArguments { editor, .. } = &mut self.stage {
            editor.backspace();
        }
    }

    pub fn confirm(&mut self) -> WorkflowOutcome {
        self.message = None;
        match &mut self.stage {
            WorkflowStage::SelectWorkflow { selection, files } => {
                let Some(index) = selection.selected_index() else {
                    return WorkflowOutcome::None;
                };
                let Some(file) = files.get(index) else {
                    return WorkflowOutcome::None;
                };
                self.stage = WorkflowStage::EnterArguments {
                    file: file.clone(),
                    editor: Editor::new(),
                };
                WorkflowOutcome::None
            }
            WorkflowStage::EnterArguments { file, editor } => WorkflowOutcome::Launch {
                file: file.clone(),
                arguments: editor.text(),
            },
        }
    }

    pub fn cancel(&mut self) -> WorkflowOutcome {
        WorkflowOutcome::Close
    }
}