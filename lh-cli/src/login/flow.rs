use crate::{composer::Editor, selection::Selection};

#[derive(Clone, Debug)]
pub struct ProviderChoice {
    pub id: String,
    pub method: String,
    pub is_login: bool,
    pub configured: bool,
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
    pub message_is_error: bool,
    pub logout: bool,
    choices_backup: Vec<ProviderChoice>,
}

impl LoginFlow {
    pub fn new(providers: Vec<ProviderChoice>, logout: bool) -> Self {
        let selection = build_provider_selection(&providers);
        Self {
            stage: LoginStage::SelectProvider {
                selection,
                choices: providers.clone(),
            },
            message: None,
            message_is_error: false,
            logout,
            choices_backup: providers,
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
        self.message = None;
        self.message_is_error = false;
        match &self.stage {
            LoginStage::SelectProvider { selection, choices } => {
                let Some(choice) = selection
                    .selected_index()
                    .and_then(|index| choices.get(index))
                else {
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
            LoginStage::EnterCredential {
                provider_id,
                editor,
            } => {
                let key = editor.text().trim().to_owned();
                if key.is_empty() {
                    self.message = Some("API key cannot be empty".to_owned());
                    self.message_is_error = true;
                    return LoginOutcome::None;
                }
                LoginOutcome::StoreKey {
                    provider_id: provider_id.clone(),
                    key,
                }
            }
            LoginStage::Subscription { .. } => LoginOutcome::None,
        }
    }

    pub fn input(&mut self, text: &str) {
        match &mut self.stage {
            LoginStage::SelectProvider { selection, .. } => {
                let mut filter = selection.filter().to_owned();
                filter.push_str(text);
                selection.set_filter(&filter);
            }
            LoginStage::EnterCredential { editor, .. } => {
                editor.insert(&text.replace(['\r', '\n'], ""));
            }
            LoginStage::Subscription { .. } => {}
        }
    }

    pub fn backspace(&mut self) {
        match &mut self.stage {
            LoginStage::SelectProvider { selection, .. } => {
                let mut filter = selection.filter().to_owned();
                filter.pop();
                selection.set_filter(&filter);
            }
            LoginStage::EnterCredential { editor, .. } => {
                editor.backspace();
            }
            LoginStage::Subscription { .. } => {}
        }
    }

    pub fn active_editor_mut(&mut self) -> Option<&mut Editor> {
        match &mut self.stage {
            LoginStage::EnterCredential { editor, .. } => Some(editor),
            _ => None,
        }
    }

    pub fn show_subscription(&mut self, provider_id: &str, url: &str) {
        self.stage = LoginStage::Subscription {
            provider_id: provider_id.to_owned(),
            url: url.to_owned(),
        };
    }

    pub fn cancel(&mut self) -> LoginOutcome {
        match &self.stage {
            LoginStage::SelectProvider { .. } => LoginOutcome::Close,
            LoginStage::EnterCredential { .. } | LoginStage::Subscription { .. } => {
                self.message = None;
                self.message_is_error = false;
                self.stage = LoginStage::SelectProvider {
                    selection: build_provider_selection(&self.choices_backup),
                    choices: self.choices_backup.clone(),
                };
                LoginOutcome::None
            }
        }
    }
}

fn build_provider_selection(providers: &[ProviderChoice]) -> Selection {
    let labels = providers
        .iter()
        .map(|choice| {
            let badge = if choice.configured {
                " [configured]"
            } else {
                ""
            };
            format!("{} ({}){badge}", choice.id, choice.method)
        })
        .collect();
    Selection::new(labels)
}
