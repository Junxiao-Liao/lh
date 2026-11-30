use lh_core::WriteScope;

use crate::{
    composer::Editor,
    config::{ConfigPageId, ConfigRoute},
    selection::Selection,
};

use super::custom_provider::{CustomProviderForm, CustomProviderSpec};

pub fn add_custom_provider_row() -> String {
    rust_i18n::t!(super::strings::ADD_CUSTOM_PROVIDER).to_string()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoginContinuation {
    Close,
    ReturnToConfig {
        route: ConfigRoute,
        scope: WriteScope,
        onboarding_entry_page: Option<ConfigPageId>,
    },
    ReturnToOnboarding,
}

#[derive(Clone, Debug)]
pub struct ProviderChoice {
    pub id: String,
    pub method: String,
    pub is_login: bool,
    pub configured: bool,
    pub auth_is_none: bool,
}

#[derive(Clone, Debug)]
pub enum LoginStage {
    SelectProvider {
        selection: Selection,
        choices: Vec<ProviderChoice>,
        filter_editor: Editor,
    },
    EnterCredential {
        provider_id: String,
        editor: Editor,
    },
    Subscription {
        provider_id: String,
        url: String,
    },
    CustomProvider(Box<CustomProviderForm>),
}

#[derive(Clone, Debug)]
pub enum LoginOutcome {
    None,
    StoreKey { provider_id: String, key: String },
    Remove { provider_id: String, method: String },
    BeginSubscription { provider_id: String, method: String },
    CreateCustomProvider(CustomProviderSpec),
    Close,
}

pub struct LoginFlow {
    pub stage: LoginStage,
    pub message: Option<String>,
    pub message_is_error: bool,
    pub logout: bool,
    pub continuation: LoginContinuation,
    pub direct_from_onboarding: bool,
    pub scroll_offset: Option<usize>,
    choices_backup: Vec<ProviderChoice>,
}

impl LoginFlow {
    pub fn new(providers: Vec<ProviderChoice>, logout: bool) -> Self {
        Self::with_continuation(providers, logout, LoginContinuation::Close)
    }

    pub fn with_continuation(
        providers: Vec<ProviderChoice>,
        logout: bool,
        continuation: LoginContinuation,
    ) -> Self {
        let selection = build_provider_selection(&providers, logout);
        Self {
            stage: LoginStage::SelectProvider {
                selection,
                choices: providers.clone(),
                filter_editor: Editor::new(),
            },
            message: None,
            message_is_error: false,
            logout,
            continuation,
            direct_from_onboarding: false,
            scroll_offset: None,
            choices_backup: providers,
        }
    }

    pub fn move_up(&mut self) {
        match &mut self.stage {
            LoginStage::SelectProvider { selection, .. } => {
                selection.move_up();
                self.scroll_offset = None;
            }
            LoginStage::CustomProvider(form) => {
                form.move_up();
                self.scroll_offset = None;
            }
            _ => {}
        }
    }

    pub fn move_down(&mut self) {
        match &mut self.stage {
            LoginStage::SelectProvider { selection, .. } => {
                selection.move_down();
                self.scroll_offset = None;
            }
            LoginStage::CustomProvider(form) => {
                form.move_down();
                self.scroll_offset = None;
            }
            _ => {}
        }
    }

    pub fn confirm(&mut self) -> LoginOutcome {
        self.message = None;
        self.message_is_error = false;
        match &mut self.stage {
            LoginStage::SelectProvider { selection, choices, .. } => {
                let Some(index) = selection.selected_index() else {
                    return LoginOutcome::None;
                };
                if !self.logout && index == choices.len() {
                    self.stage = LoginStage::CustomProvider(Box::default());
                    self.scroll_offset = None;
                    return LoginOutcome::None;
                }
                let Some(choice) = choices.get(index) else {
                    return LoginOutcome::None;
                };
                if self.logout {
                    return LoginOutcome::Remove {
                        provider_id: choice.id.clone(),
                        method: choice.method.clone(),
                    };
                }
                if choice.auth_is_none {
                    self.message = Some(rust_i18n::t!(super::strings::AUTH_NOT_REQUIRED, provider = choice.id.as_str()).to_string());
                    return LoginOutcome::None;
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
                self.scroll_offset = None;
                LoginOutcome::None
            }
            LoginStage::EnterCredential {
                provider_id,
                editor,
            } => {
                let key = editor.text().trim().to_owned();
                if key.is_empty() {
                    self.message = Some(rust_i18n::t!(super::strings::ERROR_EMPTY_KEY).to_string());
                    self.message_is_error = true;
                    return LoginOutcome::None;
                }
                LoginOutcome::StoreKey {
                    provider_id: provider_id.clone(),
                    key,
                }
            }
            LoginStage::Subscription { .. } => LoginOutcome::None,
            LoginStage::CustomProvider(form) => {
                let outcome = match form.advance() {
                    Some(spec) => LoginOutcome::CreateCustomProvider(spec),
                    None => LoginOutcome::None,
                };
                self.scroll_offset = None;
                outcome
            }
        }
    }

    pub fn input(&mut self, text: &str) {
        let cleaned = text.replace(['\r', '\n'], "");
        match &mut self.stage {
            LoginStage::SelectProvider {
                selection,
                filter_editor,
                ..
            } => {
                filter_editor.insert(&cleaned);
                selection.set_filter(&filter_editor.text());
            }
            LoginStage::EnterCredential { editor, .. } => {
                editor.insert(&cleaned);
            }
            LoginStage::CustomProvider(form) => form.input(&cleaned),
            LoginStage::Subscription { .. } => {}
        }
    }

    pub fn backspace(&mut self) {
        match &mut self.stage {
            LoginStage::SelectProvider {
                selection,
                filter_editor,
                ..
            } => {
                filter_editor.backspace();
                selection.set_filter(&filter_editor.text());
            }
            LoginStage::EnterCredential { editor, .. } => {
                editor.backspace();
            }
            LoginStage::CustomProvider(form) => form.backspace(),
            LoginStage::Subscription { .. } => {}
        }
    }

    pub fn sync_filter(&mut self) {
        if let LoginStage::SelectProvider {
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

    pub fn set_scroll(&mut self, offset: usize) {
        self.scroll_offset = Some(offset);
    }

    pub fn active_editor(&self) -> Option<&Editor> {
        match &self.stage {
            LoginStage::SelectProvider { filter_editor, .. } => Some(filter_editor),
            LoginStage::EnterCredential { editor, .. } => Some(editor),
            LoginStage::CustomProvider(form) => form.active_editor(),
            LoginStage::Subscription { .. } => None,
        }
    }

    pub fn active_editor_mut(&mut self) -> Option<&mut Editor> {
        match &mut self.stage {
            LoginStage::SelectProvider { filter_editor, .. } => Some(filter_editor),
            LoginStage::EnterCredential { editor, .. } => Some(editor),
            LoginStage::CustomProvider(form) => form.active_editor_mut(),
            LoginStage::Subscription { .. } => None,
        }
    }

    pub fn show_subscription(&mut self, provider_id: &str, url: &str) {
        self.stage = LoginStage::Subscription {
            provider_id: provider_id.to_owned(),
            url: url.to_owned(),
        };
    }

    pub fn cancel(&mut self) -> LoginOutcome {
        match &mut self.stage {
            LoginStage::SelectProvider { .. } => LoginOutcome::Close,
            LoginStage::CustomProvider(form) => {
                let at_first_step = form.step_back();
                if self.direct_from_onboarding && at_first_step {
                    return LoginOutcome::Close;
                }
                if at_first_step {
                    self.message = None;
                    self.message_is_error = false;
                    self.stage = LoginStage::SelectProvider {
                        selection: build_provider_selection(&self.choices_backup, self.logout),
                        choices: self.choices_backup.clone(),
                        filter_editor: Editor::new(),
                    };
                    self.scroll_offset = None;
                }
                LoginOutcome::None
            }
            LoginStage::EnterCredential { .. } | LoginStage::Subscription { .. } => {
                if self.direct_from_onboarding {
                    return LoginOutcome::Close;
                }
                self.message = None;
                self.message_is_error = false;
                self.stage = LoginStage::SelectProvider {
                    selection: build_provider_selection(&self.choices_backup, self.logout),
                    choices: self.choices_backup.clone(),
                    filter_editor: Editor::new(),
                };
                self.scroll_offset = None;
                LoginOutcome::None
            }
        }
    }
}

fn build_provider_selection(providers: &[ProviderChoice], logout: bool) -> Selection {
    let mut labels: Vec<String> = providers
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
    if !logout {
        labels.push(add_custom_provider_row());
    }
    Selection::new(labels)
}
