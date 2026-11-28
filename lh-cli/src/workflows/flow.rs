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
    files_backup: Vec<WorkflowFile>,
}

pub enum WorkflowOutcome {
    None,
    Launch { file: WorkflowFile, arguments: String },
    Close,
}

impl WorkflowFlow {
    pub fn new(files: Vec<WorkflowFile>) -> Self {
        let selection = build_workflow_selection(&files);
        Self {
            stage: WorkflowStage::SelectWorkflow {
                selection,
                files: files.clone(),
            },
            message: None,
            files_backup: files,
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
        match &mut self.stage {
            WorkflowStage::SelectWorkflow { selection, .. } => {
                let mut filter = selection.filter().to_owned();
                filter.push_str(text);
                selection.set_filter(&filter);
            }
            WorkflowStage::EnterArguments { editor, .. } => {
                editor.insert(text);
            }
        }
    }

    pub fn backspace(&mut self) {
        match &mut self.stage {
            WorkflowStage::SelectWorkflow { selection, .. } => {
                let mut filter = selection.filter().to_owned();
                filter.pop();
                selection.set_filter(&filter);
            }
            WorkflowStage::EnterArguments { editor, .. } => {
                editor.backspace();
            }
        }
    }

    pub fn active_editor_mut(&mut self) -> Option<&mut Editor> {
        match &mut self.stage {
            WorkflowStage::EnterArguments { editor, .. } => Some(editor),
            _ => None,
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
        match &self.stage {
            WorkflowStage::SelectWorkflow { .. } => WorkflowOutcome::Close,
            WorkflowStage::EnterArguments { .. } => {
                self.message = None;
                self.stage = WorkflowStage::SelectWorkflow {
                    selection: build_workflow_selection(&self.files_backup),
                    files: self.files_backup.clone(),
                };
                WorkflowOutcome::None
            }
        }
    }
}

fn build_workflow_selection(files: &[WorkflowFile]) -> Selection {
    let labels: Vec<String> = files
        .iter()
        .map(|file| format!("{} ({})", file.name, file.origin.as_str()))
        .collect();
    Selection::new(labels)
}
