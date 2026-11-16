//! The `/login` and `/logout` state machine: select a provider, then take the
//! credential as text (API key) or start the subscription flow. A selection
//! never takes a typed choice; the credential is free-form text.

use crate::{composer::Editor, selection::Selection};

#[derive(Clone, Debug)]
pub struct ProviderChoice {
    pub id: String,
    pub method: String,
    pub is_login: bool,
}

#[derive(Clone, Debug)]
pub enum LoginStage {
    SelectProvider {
        selection: Selection,
        choices: Vec<ProviderChoice>,
    },
    EnterCredential {
        provider_id: String,
        editor: Editor,
    },
    Subscription {
        provider_id: String,
        url: String,
    },
}

#[derive(Clone, Debug)]
pub enum LoginOutcome {
    None,
    StoreKey { provider_id: String, key: String },
    Remove { provider_id: String, method: String },
    BeginSubscription { provider_id: String, method: String },
    Close,
}

pub struct LoginFlow {
    pub stage: LoginStage,
    pub message: Option<String>,
    pub logout: bool,
}

impl LoginFlow {
    pub fn new(providers: Vec<ProviderChoice>, logout: bool) -> Self {
        let labels = providers
            .iter()
            .map(|choice| format!("{} ({})", choice.id, choice.method))
            .collect();
        Self {
            stage: LoginStage::SelectProvider {
                selection: Selection::new(labels),
                choices: providers,
            },
            message: None,
            logout,
        }
    }

    pub fn move_up(&mut self) {
        if let LoginStage::SelectProvider { selection, .. } = &mut self.stage {
            selection.move_up();
        }
    }

    pub fn move_down(&mut self) {
        if let LoginStage::SelectProvider { selection, .. } = &mut self.stage {
            selection.move_down();
        }
    }

    pub fn confirm(&mut self) -> LoginOutcome {
        match &self.stage {
            LoginStage::SelectProvider { selection, choices } => {
                let Some(choice) = selection.selected_index().and_then(|index| choices.get(index)) else {
                    return LoginOutcome::None;
                };
                if self.logout {
                    return LoginOutcome::Remove {
                        provider_id: choice.id.clone(),
                        method: choice.method.clone(),
                    };
                }
                if choice.is_login {
                    return LoginOutcome::BeginSubscription {
                        provider_id: choice.id.clone(),
                        method: choice.method.clone(),
                    };
                }
                self.stage = LoginStage::EnterCredential {
                    provider_id: choice.id.clone(),
                    editor: Editor::new(),
                };
                LoginOutcome::None
            }
            LoginStage::EnterCredential { provider_id, editor } => LoginOutcome::StoreKey {
                provider_id: provider_id.clone(),
                key: editor.text(),
            },
            LoginStage::Subscription { .. } => LoginOutcome::None,
        }
    }

    pub fn input(&mut self, text: &str) {
        if let LoginStage::EnterCredential { editor, .. } = &mut self.stage {
            editor.insert(text);
        }
    }

    pub fn backspace(&mut self) {
        if let LoginStage::EnterCredential { editor, .. } = &mut self.stage {
            editor.backspace();
        }
    }

    pub fn show_subscription(&mut self, provider_id: &str, url: &str) {
        self.stage = LoginStage::Subscription {
            provider_id: provider_id.to_owned(),
            url: url.to_owned(),
        };
    }

    pub fn cancel(&mut self) -> LoginOutcome {
        LoginOutcome::Close
    }
}