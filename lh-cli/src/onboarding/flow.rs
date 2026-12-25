use lh_core::api::config::WriteScope;

use crate::{config::choice_values, terminal::Key, ui::RowMove};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupItem {
    Provider,
    Model,
    Permissions,
    Editing,
    Extension,
    Start,
}

impl SetupItem {
    pub const ALL: [SetupItem; 6] = [
        Self::Provider,
        Self::Model,
        Self::Permissions,
        Self::Editing,
        Self::Extension,
        Self::Start,
    ];

    pub fn setting_key(self) -> Option<&'static str> {
        match self {
            Self::Permissions => Some("approval.mode"),
            Self::Editing => Some("edit.mode"),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuitChoice {
    Stay,
    Exit,
}

pub struct SetupValues<'a> {
    pub connected_providers: Vec<&'a str>,
    pub model: Option<String>,
    pub permission_mode: &'a str,
    pub edit_mode: &'a str,
}

impl SetupValues<'_> {
    pub fn is_ready(&self) -> bool {
        self.first_missing().is_none()
    }

    pub fn first_missing(&self) -> Option<SetupItem> {
        if self.connected_providers.is_empty() {
            return Some(SetupItem::Provider);
        }
        self.model.is_none().then_some(SetupItem::Model)
    }

    pub fn setting_value(&self, item: SetupItem) -> &str {
        match item {
            SetupItem::Permissions => self.permission_mode,
            SetupItem::Editing => self.edit_mode,
            _ => "",
        }
    }
}

pub struct OpenChoice {
    pub item: SetupItem,
    pub values: Vec<String>,
    pub selected: usize,
}

pub enum OnboardingOutcome {
    Stay,
    Leave,
    ChooseProvider,
    ChooseModel,
    AddExtension,
    Save {
        key: &'static str,
        value: String,
        scope: WriteScope,
    },
}

pub struct OnboardingFlow {
    pub selected: SetupItem,
    pub open_choice: Option<OpenChoice>,
    pub scope: WriteScope,
    pub quit_question: Option<QuitChoice>,
    pub error: Option<String>,
}

impl OnboardingFlow {
    pub fn starting_at(first_missing: SetupItem) -> Self {
        Self {
            selected: first_missing,
            open_choice: None,
            scope: WriteScope::Project,
            quit_question: None,
            error: None,
        }
    }

    pub fn row_count(&self) -> usize {
        self.open_choice
            .as_ref()
            .map_or(SetupItem::ALL.len(), |choice| choice.values.len())
    }

    pub fn select_row(&mut self, row: usize) {
        match &mut self.open_choice {
            Some(choice) => choice.selected = row.min(choice.values.len().saturating_sub(1)),
            None => {
                self.selected = SetupItem::ALL.get(row).copied().unwrap_or(SetupItem::Start);
            }
        }
    }

    pub fn selected_row(&self) -> usize {
        match &self.open_choice {
            Some(choice) => choice.selected,
            None => self.selected as usize,
        }
    }

    pub fn handle_key(&mut self, key: Key, values: &SetupValues<'_>) -> OnboardingOutcome {
        if let Some(choice) = self.quit_question {
            return self.answer_quit_question(key, choice);
        }
        if let Some(movement) = RowMove::from_key(key) {
            self.select_row(movement.applied(self.selected_row(), self.row_count()));
            return OnboardingOutcome::Stay;
        }
        match key {
            Key::Ctrl('s') => {
                self.scope = match self.scope {
                    WriteScope::Project => WriteScope::Global,
                    WriteScope::Global => WriteScope::Project,
                };
            }
            Key::Esc if self.open_choice.take().is_some() => {}
            Key::Esc if values.is_ready() => return OnboardingOutcome::Leave,
            Key::Esc => self.quit_question = Some(QuitChoice::Stay),
            Key::Enter => return self.confirm(values),
            _ => {}
        }
        OnboardingOutcome::Stay
    }

    fn confirm(&mut self, values: &SetupValues<'_>) -> OnboardingOutcome {
        self.error = None;
        if let Some(choice) = self.open_choice.take() {
            let saved = choice
                .item
                .setting_key()
                .zip(choice.values.into_iter().nth(choice.selected));
            return saved.map_or(OnboardingOutcome::Stay, |(key, value)| {
                OnboardingOutcome::Save {
                    key,
                    value,
                    scope: self.scope,
                }
            });
        }
        match self.selected {
            SetupItem::Provider => return OnboardingOutcome::ChooseProvider,
            SetupItem::Model => return OnboardingOutcome::ChooseModel,
            SetupItem::Extension => return OnboardingOutcome::AddExtension,
            SetupItem::Permissions | SetupItem::Editing => {
                self.open_choice = open_choice(self.selected, values);
            }
            SetupItem::Start => match values.first_missing() {
                Some(missing) => self.selected = missing,
                None => return OnboardingOutcome::Leave,
            },
        }
        OnboardingOutcome::Stay
    }

    fn answer_quit_question(&mut self, key: Key, choice: QuitChoice) -> OnboardingOutcome {
        self.quit_question = match (key, choice) {
            (Key::Enter, QuitChoice::Exit) => return OnboardingOutcome::Leave,
            (Key::Enter, QuitChoice::Stay) | (Key::Esc, _) => None,
            (Key::Right, _) => Some(QuitChoice::Exit),
            (Key::Left, _) => Some(QuitChoice::Stay),
            _ => Some(choice),
        };
        OnboardingOutcome::Stay
    }
}

fn open_choice(item: SetupItem, current: &SetupValues<'_>) -> Option<OpenChoice> {
    let values = choice_values(item.setting_key()?)?;
    let selected = values
        .iter()
        .position(|value| value == current.setting_value(item))
        .unwrap_or(0);
    Some(OpenChoice {
        item,
        values,
        selected,
    })
}
