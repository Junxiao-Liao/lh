//! The `/subtask` flow: pick a built-in agent, then write the task brief.
//! A disabled agent stays listed with an actionable message; the launch
//! hands agent and task to the runner, which parks mid-turn.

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
        let labels: Vec<String> = agents
            .iter()
            .map(|agent| {
                let runner = match (&agent.harness, &agent.model) {
                    (Some(harness), _) => format!("harness {harness}"),
                    (None, Some(model)) => model.clone(),
                    (None, None) => "no model configured".to_owned(),
                };
                if agent.harness.is_some() {
                    format!("{} ({}) — {runner}", agent.name, agent.access.as_str())
                } else {
                    format!(
                        "{} [{}] ({}) — {runner}",
                        agent.name,
                        agent.backend,
                        agent.access.as_str()
                    )
                }
            })
            .collect();
        Self {
            stage: SubtaskStage::SelectAgent {
                selection: Selection::new(labels),
                agents,
            },
            message: None,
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
        if let SubtaskStage::EnterTask { editor, .. } = &mut self.stage {
            editor.insert(text);
        }
    }

    pub fn backspace(&mut self) {
        if let SubtaskStage::EnterTask { editor, .. } = &mut self.stage {
            editor.backspace();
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
        SubtaskOutcome::Close
    }
}