use lh_core::WorkflowFile;

use crate::{composer::Editor, selection::Selection};

pub enum WorkflowStage {
    SelectWorkflow {
        selection: Selection,
        files: Vec<WorkflowFile>,
        filter_editor: Editor,
    },
    EnterArguments {
        file: WorkflowFile,
        editor: Editor,
    },
}

pub struct WorkflowFlow {
    pub stage: WorkflowStage,
    pub message: Option<String>,
    pub scroll_offset: Option<usize>,
    files_backup: Vec<WorkflowFile>,
}

pub enum WorkflowOutcome {
    None,
    Launch {
        file: WorkflowFile,
        arguments: String,
    },
    Close,
}

impl WorkflowFlow {
    pub fn new(files: Vec<WorkflowFile>) -> Self {
        let selection = build_workflow_selection(&files);
        Self {
            stage: WorkflowStage::SelectWorkflow {
                selection,
                files: files.clone(),
                filter_editor: Editor::new(),
            },
            message: None,
            scroll_offset: None,
            files_backup: files,
        }
    }

    pub fn move_up(&mut self) {
        if let WorkflowStage::SelectWorkflow { selection, .. } = &mut self.stage {
            selection.move_up();
            self.scroll_offset = None;
        }
    }

    pub fn move_down(&mut self) {
        if let WorkflowStage::SelectWorkflow { selection, .. } = &mut self.stage {
            selection.move_down();
            self.scroll_offset = None;
        }
    }

    pub fn move_page_up(&mut self) {
        if let WorkflowStage::SelectWorkflow { selection, .. } = &mut self.stage {
            selection.move_page_up(8);
            self.scroll_offset = None;
        }
    }

    pub fn move_page_down(&mut self) {
        if let WorkflowStage::SelectWorkflow { selection, .. } = &mut self.stage {
            selection.move_page_down(8);
            self.scroll_offset = None;
        }
    }

    pub fn input(&mut self, text: &str) {
        match &mut self.stage {
            WorkflowStage::SelectWorkflow {
                selection,
                filter_editor,
                ..
            } => {
                filter_editor.insert(text);
                selection.set_filter(&filter_editor.text());
                self.scroll_offset = None;
            }
            WorkflowStage::EnterArguments { editor, .. } => {
                editor.insert(text);
            }
        }
    }

    pub fn backspace(&mut self) {
        match &mut self.stage {
            WorkflowStage::SelectWorkflow {
                selection,
                filter_editor,
                ..
            } => {
                filter_editor.backspace();
                selection.set_filter(&filter_editor.text());
                self.scroll_offset = None;
            }
            WorkflowStage::EnterArguments { editor, .. } => {
                editor.backspace();
            }
        }
    }

    pub fn sync_filter(&mut self) {
        if let WorkflowStage::SelectWorkflow {
            selection,
            filter_editor,
            ..
        } = &mut self.stage
        {
            let text = filter_editor.text();
            if selection.filter() != text {
                selection.set_filter(&text);
                self.scroll_offset = None;
            }
        }
    }

    pub fn clear_input(&mut self) {
        if let Some(editor) = self.active_editor_mut() {
            editor.clear();
        }
        self.sync_filter();
    }

    pub fn active_editor_mut(&mut self) -> Option<&mut Editor> {
        match &mut self.stage {
            WorkflowStage::SelectWorkflow { filter_editor, .. } => Some(filter_editor),
            WorkflowStage::EnterArguments { editor, .. } => Some(editor),
        }
    }

    pub fn set_scroll(&mut self, offset: usize) {
        self.scroll_offset = Some(offset);
    }

    pub fn confirm(&mut self) -> WorkflowOutcome {
        self.message = None;
        match &mut self.stage {
            WorkflowStage::SelectWorkflow {
                selection, files, ..
            } => {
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
                self.scroll_offset = None;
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
                    filter_editor: Editor::new(),
                };
                self.scroll_offset = None;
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
