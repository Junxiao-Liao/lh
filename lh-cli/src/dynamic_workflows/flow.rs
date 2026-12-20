use lh_core::DynamicWorkflowFile;

use crate::{composer::Editor, selection::Selection};

pub enum DynamicWorkflowStage {
    SelectDynamicWorkflow {
        selection: Selection,
        files: Vec<DynamicWorkflowFile>,
        filter_editor: Editor,
    },
    EnterArguments {
        file: DynamicWorkflowFile,
        editor: Editor,
    },
}

pub struct DynamicWorkflowFlow {
    pub stage: DynamicWorkflowStage,
    pub message: Option<String>,
    pub scroll_offset: Option<usize>,
    files_backup: Vec<DynamicWorkflowFile>,
}

pub enum DynamicWorkflowOutcome {
    None,
    Launch {
        file: DynamicWorkflowFile,
        arguments: String,
    },
    Close,
}

impl DynamicWorkflowFlow {
    pub fn new(files: Vec<DynamicWorkflowFile>) -> Self {
        let selection = build_dynamic_workflow_selection(&files);
        Self {
            stage: DynamicWorkflowStage::SelectDynamicWorkflow {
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
        if let DynamicWorkflowStage::SelectDynamicWorkflow { selection, .. } = &mut self.stage {
            selection.move_up();
            self.scroll_offset = None;
        }
    }

    pub fn move_down(&mut self) {
        if let DynamicWorkflowStage::SelectDynamicWorkflow { selection, .. } = &mut self.stage {
            selection.move_down();
            self.scroll_offset = None;
        }
    }

    pub fn move_page_up(&mut self) {
        if let DynamicWorkflowStage::SelectDynamicWorkflow { selection, .. } = &mut self.stage {
            selection.move_page_up(8);
            self.scroll_offset = None;
        }
    }

    pub fn move_page_down(&mut self) {
        if let DynamicWorkflowStage::SelectDynamicWorkflow { selection, .. } = &mut self.stage {
            selection.move_page_down(8);
            self.scroll_offset = None;
        }
    }

    pub fn input(&mut self, text: &str) {
        match &mut self.stage {
            DynamicWorkflowStage::SelectDynamicWorkflow {
                selection,
                filter_editor,
                ..
            } => {
                filter_editor.insert(text);
                selection.set_filter(&filter_editor.text());
                self.scroll_offset = None;
            }
            DynamicWorkflowStage::EnterArguments { editor, .. } => {
                editor.insert(text);
            }
        }
    }

    pub fn backspace(&mut self) {
        match &mut self.stage {
            DynamicWorkflowStage::SelectDynamicWorkflow {
                selection,
                filter_editor,
                ..
            } => {
                filter_editor.backspace();
                selection.set_filter(&filter_editor.text());
                self.scroll_offset = None;
            }
            DynamicWorkflowStage::EnterArguments { editor, .. } => {
                editor.backspace();
            }
        }
    }

    pub fn sync_filter(&mut self) {
        if let DynamicWorkflowStage::SelectDynamicWorkflow {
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
            DynamicWorkflowStage::SelectDynamicWorkflow { filter_editor, .. } => {
                Some(filter_editor)
            }
            DynamicWorkflowStage::EnterArguments { editor, .. } => Some(editor),
        }
    }

    pub fn set_scroll(&mut self, offset: usize) {
        self.scroll_offset = Some(offset);
    }

    pub fn confirm(&mut self) -> DynamicWorkflowOutcome {
        self.message = None;
        match &mut self.stage {
            DynamicWorkflowStage::SelectDynamicWorkflow {
                selection, files, ..
            } => {
                let Some(index) = selection.selected_index() else {
                    return DynamicWorkflowOutcome::None;
                };
                let Some(file) = files.get(index) else {
                    return DynamicWorkflowOutcome::None;
                };
                self.stage = DynamicWorkflowStage::EnterArguments {
                    file: file.clone(),
                    editor: Editor::new(),
                };
                self.scroll_offset = None;
                DynamicWorkflowOutcome::None
            }
            DynamicWorkflowStage::EnterArguments { file, editor } => {
                DynamicWorkflowOutcome::Launch {
                    file: file.clone(),
                    arguments: editor.text(),
                }
            }
        }
    }

    pub fn cancel(&mut self) -> DynamicWorkflowOutcome {
        match &self.stage {
            DynamicWorkflowStage::SelectDynamicWorkflow { .. } => DynamicWorkflowOutcome::Close,
            DynamicWorkflowStage::EnterArguments { .. } => {
                self.message = None;
                self.stage = DynamicWorkflowStage::SelectDynamicWorkflow {
                    selection: build_dynamic_workflow_selection(&self.files_backup),
                    files: self.files_backup.clone(),
                    filter_editor: Editor::new(),
                };
                self.scroll_offset = None;
                DynamicWorkflowOutcome::None
            }
        }
    }
}

fn build_dynamic_workflow_selection(files: &[DynamicWorkflowFile]) -> Selection {
    let labels: Vec<String> = files
        .iter()
        .map(|file| format!("{} ({})", file.name, file.origin.as_str()))
        .collect();
    Selection::new(labels)
}
