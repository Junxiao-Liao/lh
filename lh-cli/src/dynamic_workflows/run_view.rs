use lh_core::api::{
    dynamic_workflows::{
        DynamicWorkflowAgent, DynamicWorkflowOrigin, DynamicWorkflowRunDetails,
        DynamicWorkflowRunState,
    },
    storage::SessionId,
};

use crate::{
    composer::Editor,
    keymap::Action,
    search_list::edit_text,
    terminal::Key,
    ui::{RowMove, StatusBannerTone},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SelectedRow {
    Run,
    Agent(i64),
}

pub struct RunView {
    pub details: DynamicWorkflowRunDetails,
    pub scroll: Option<usize>,
    pub save_name: Option<Editor>,
    pub notice: Option<(String, StatusBannerTone)>,
    selected: SelectedRow,
}

pub enum RunAction {
    OpenAgent(SessionId),
    ShowText,
    Stop,
    StopAgent(i64),
    Resume,
    Save(String),
}

pub enum RunOutcome {
    Stay,
    Back,
    Act(RunAction),
}

impl RunView {
    pub fn new(details: DynamicWorkflowRunDetails) -> Self {
        Self {
            details,
            scroll: None,
            save_name: None,
            notice: None,
            selected: SelectedRow::Run,
        }
    }

    pub fn refresh(&mut self, details: DynamicWorkflowRunDetails) {
        self.details = details;
        if self.selected_agent().is_none() {
            self.selected = SelectedRow::Run;
        }
    }

    pub fn agents(&self) -> impl Iterator<Item = &DynamicWorkflowAgent> {
        self.details.phases.iter().flat_map(|phase| &phase.agents)
    }

    pub fn selected_agent(&self) -> Option<&DynamicWorkflowAgent> {
        self.agents()
            .find(|agent| self.selected == SelectedRow::Agent(agent.summary.start_order))
    }

    pub fn selected_position(&self) -> usize {
        self.agents()
            .position(|agent| self.selected == SelectedRow::Agent(agent.summary.start_order))
            .map_or(0, |position| position + 1)
    }

    pub fn select_position(&mut self, position: usize) {
        let agent = position
            .checked_sub(1)
            .and_then(|index| self.agents().nth(index));
        self.selected = agent.map_or(SelectedRow::Run, |agent| {
            SelectedRow::Agent(agent.summary.start_order)
        });
    }

    pub fn click(&mut self, position: usize) -> bool {
        let was_selected = self.selected_position() == position;
        self.select_position(position);
        was_selected
    }

    pub fn can_stop(&self) -> bool {
        self.is_running()
            && self
                .selected_agent()
                .is_none_or(|agent| agent.summary.state.is_active())
    }

    pub fn can_resume(&self) -> bool {
        matches!(
            self.details.overview.state,
            DynamicWorkflowRunState::Failed | DynamicWorkflowRunState::Interrupted
        )
    }

    pub fn can_save(&self) -> bool {
        self.details.overview.origin == DynamicWorkflowOrigin::Model
    }

    pub fn can_open(&self) -> bool {
        self.selected_agent()
            .is_none_or(|agent| agent.summary.child_session_id.is_some())
    }

    pub fn is_running(&self) -> bool {
        self.details.overview.state == DynamicWorkflowRunState::Running
    }

    pub fn saved(&mut self, result: Result<String, String>) {
        self.notice = Some(match result {
            Ok(text) => {
                self.save_name = None;
                (text, StatusBannerTone::Success)
            }
            Err(error) => (error, StatusBannerTone::Error),
        });
    }

    pub fn handle_key(&mut self, key: Key, action: Option<Action>) -> RunOutcome {
        self.notice = None;
        if let Some(name) = &mut self.save_name {
            match key {
                Key::Esc => self.save_name = None,
                Key::Enter => return RunOutcome::Act(RunAction::Save(name.text())),
                _ => {
                    edit_text(name, key, action);
                }
            }
            return RunOutcome::Stay;
        }
        let act = match key {
            Key::Esc => return RunOutcome::Back,
            Key::Enter => self.open_selected(),
            Key::Char('x') if self.can_stop() => {
                Some(self.selected_agent().map_or(RunAction::Stop, |agent| {
                    RunAction::StopAgent(agent.summary.start_order)
                }))
            }
            Key::Char('r') if self.can_resume() => Some(RunAction::Resume),
            Key::Char('s') if self.can_save() => {
                let mut editor = Editor::new();
                editor.set_text(&usable_name(&self.details.overview.name));
                self.save_name = Some(editor);
                None
            }
            _ => {
                if let Some(movement) = RowMove::from_key(key) {
                    let count = self.agents().count() + 1;
                    self.select_position(movement.applied(self.selected_position(), count));
                    self.scroll = None;
                }
                None
            }
        };
        act.map_or(RunOutcome::Stay, RunOutcome::Act)
    }

    fn open_selected(&self) -> Option<RunAction> {
        match self.selected_agent() {
            None => Some(RunAction::ShowText),
            Some(agent) => agent
                .summary
                .child_session_id
                .clone()
                .map(RunAction::OpenAgent),
        }
    }
}

fn usable_name(name: &str) -> String {
    name.split(|character: char| !character.is_alphanumeric() && character != '_')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}
