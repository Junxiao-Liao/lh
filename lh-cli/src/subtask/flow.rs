use lh_core::CatalogEntry;

use crate::{composer::Editor, selection::Selection};

pub enum SubtaskStage {
    SelectAgent {
        selection: Selection,
        agents: Vec<CatalogEntry>,
    },
    EnterTask {
        backend: String,
        agent: String,
        editor: Editor,
    },
}

pub struct SubtaskFlow {
    pub stage: SubtaskStage,
    pub message: Option<String>,
    agents_backup: Vec<CatalogEntry>,
}

pub enum SubtaskOutcome {
    None,
    Launch {
        backend: String,
        agent: String,
        task: String,
    },
    Close,
}

impl SubtaskFlow {
    pub fn new(agents: Vec<CatalogEntry>) -> Self {
        let selection = build_agent_selection(&agents);
        Self {
            stage: SubtaskStage::SelectAgent {
                selection,
                agents: agents.clone(),
            },
            message: None,
            agents_backup: agents,
        }
    }

    pub fn move_up(&mut self) {
        if let SubtaskStage::SelectAgent { selection, .. } = &mut self.stage {
            selection.move_up();
        }
    }

    pub fn move_down(&mut self) {
        if let SubtaskStage::SelectAgent { selection, .. } = &mut self.stage {
            selection.move_down();
        }
    }

    pub fn input(&mut self, text: &str) {
        match &mut self.stage {
            SubtaskStage::SelectAgent { selection, .. } => {
                let mut filter = selection.filter().to_owned();
                filter.push_str(text);
                selection.set_filter(&filter);
            }
            SubtaskStage::EnterTask { editor, .. } => {
                editor.insert(text);
            }
        }
    }

    pub fn backspace(&mut self) {
        match &mut self.stage {
            SubtaskStage::SelectAgent { selection, .. } => {
                let mut filter = selection.filter().to_owned();
                filter.pop();
                selection.set_filter(&filter);
            }
            SubtaskStage::EnterTask { editor, .. } => {
                editor.backspace();
            }
        }
    }

    pub fn active_editor_mut(&mut self) -> Option<&mut Editor> {
        match &mut self.stage {
            SubtaskStage::EnterTask { editor, .. } => Some(editor),
            _ => None,
        }
    }

    pub fn confirm(&mut self) -> SubtaskOutcome {
        self.message = None;
        match &mut self.stage {
            SubtaskStage::SelectAgent { selection, agents } => {
                let Some(index) = selection.selected_index() else {
                    return SubtaskOutcome::None;
                };
                let Some(agent) = agents.get(index) else {
                    return SubtaskOutcome::None;
                };
                if !agent.enabled {
                    self.message = Some(crate::subtask::strings::disabled_message(&agent.name));
                    return SubtaskOutcome::None;
                }
                self.stage = SubtaskStage::EnterTask {
                    backend: agent.backend.clone(),
                    agent: agent.name.clone(),
                    editor: Editor::new(),
                };
                SubtaskOutcome::None
            }
            SubtaskStage::EnterTask {
                backend,
                agent,
                editor,
            } => {
                let task = editor.text();
                if task.trim().is_empty() {
                    self.message = Some(crate::subtask::strings::empty_task_message());
                    return SubtaskOutcome::None;
                }
                SubtaskOutcome::Launch {
                    backend: backend.clone(),
                    agent: agent.clone(),
                    task,
                }
            }
        }
    }

    pub fn cancel(&mut self) -> SubtaskOutcome {
        match &self.stage {
            SubtaskStage::SelectAgent { .. } => SubtaskOutcome::Close,
            SubtaskStage::EnterTask { .. } => {
                self.message = None;
                self.stage = SubtaskStage::SelectAgent {
                    selection: build_agent_selection(&self.agents_backup),
                    agents: self.agents_backup.clone(),
                };
                SubtaskOutcome::None
            }
        }
    }
}

fn build_agent_selection(agents: &[CatalogEntry]) -> Selection {
    let labels: Vec<String> = agents
        .iter()
        .map(|agent| {
            let runner = match (&agent.harness, &agent.model) {
                (Some(harness), _) => format!("harness {harness}"),
                (None, Some(model)) => model.clone(),
                (None, None) => "no model configured".to_owned(),
            };
            let disabled = if agent.enabled { "" } else { " [disabled]" };
            if agent.harness.is_some() {
                format!(
                    "{} ({}) — {runner}{disabled}",
                    agent.name,
                    agent.access.as_str()
                )
            } else {
                format!(
                    "{} [{}] ({}) — {runner}{disabled}",
                    agent.name,
                    agent.backend,
                    agent.access.as_str()
                )
            }
        })
        .collect();
    Selection::new(labels)
}
