use lh_core::api::agents::CatalogEntry;
use rust_i18n::t;

use super::strings;
use crate::{
    composer::Editor,
    keymap::Action,
    search_list::{SearchList, edit_text},
    terminal::Key,
};

pub struct SubtaskPrompt {
    pub agent: String,
    pub editor: Editor,
}

pub struct SubtaskFlow {
    pub agents: Vec<CatalogEntry>,
    pub list: SearchList,
    pub prompt: Option<SubtaskPrompt>,
    pub warning: Option<String>,
}

pub enum SubtaskOutcome {
    Stay,
    Launch { agent: String, task: String },
    Close,
}

impl SubtaskFlow {
    pub fn new(agents: Vec<CatalogEntry>) -> Self {
        let labels = agents
            .iter()
            .map(|agent| format!("{} {}", agent.name, agent_detail(agent)))
            .collect();
        Self {
            agents,
            list: SearchList::new(labels),
            prompt: None,
            warning: None,
        }
    }

    pub fn handle_key(&mut self, key: Key, action: Option<Action>) -> SubtaskOutcome {
        self.warning = None;
        match (&mut self.prompt, key) {
            (None, Key::Esc) => SubtaskOutcome::Close,
            (None, Key::Enter) => {
                self.choose_selected();
                SubtaskOutcome::Stay
            }
            (None, _) => {
                self.list.handle_key(key, action);
                SubtaskOutcome::Stay
            }
            (Some(_), Key::Esc) => {
                self.prompt = None;
                SubtaskOutcome::Stay
            }
            (Some(prompt), Key::Enter) => {
                let task = prompt.editor.text();
                if task.trim().is_empty() {
                    self.warning = Some(t!(strings::EMPTY_TASK).to_string());
                    return SubtaskOutcome::Stay;
                }
                SubtaskOutcome::Launch {
                    agent: prompt.agent.clone(),
                    task,
                }
            }
            (Some(prompt), _) => {
                edit_text(&mut prompt.editor, key, action);
                SubtaskOutcome::Stay
            }
        }
    }

    pub fn choose(&mut self, agent_name: &str) {
        let visible = self.list.selection.visible();
        let named = |(index, _): &(usize, &str)| {
            self.agents
                .get(*index)
                .is_some_and(|agent| agent.name == agent_name)
        };
        if let Some(position) = visible.iter().position(named) {
            self.list.selection.select_position(position);
        }
        self.prompt = Some(SubtaskPrompt {
            agent: agent_name.to_owned(),
            editor: Editor::new(),
        });
    }

    pub fn paste(&mut self, text: &str) {
        match &mut self.prompt {
            Some(prompt) => prompt.editor.insert(text),
            None => self.list.paste(text),
        }
    }

    pub fn active_editor_mut(&mut self) -> &mut Editor {
        match &mut self.prompt {
            Some(prompt) => &mut prompt.editor,
            None => &mut self.list.search,
        }
    }

    fn choose_selected(&mut self) {
        let Some(agent) = self
            .list
            .selection
            .selected_index()
            .and_then(|index| self.agents.get(index))
        else {
            return;
        };
        if agent.enabled {
            let name = agent.name.clone();
            self.choose(&name);
        } else {
            self.warning = Some(t!(strings::DISABLED, agent = agent.name.as_str()).to_string());
        }
    }
}

pub(super) fn agent_detail(agent: &CatalogEntry) -> String {
    let state = if agent.enabled {
        agent
            .model
            .clone()
            .unwrap_or_else(|| t!(strings::NO_MODEL).to_string())
    } else {
        t!(strings::OFF).to_string()
    };
    format!("{} · {state}", agent.access.as_str())
}
