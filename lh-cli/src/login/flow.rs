use rust_i18n::t;

use super::{
    custom_provider::{CustomProviderForm, CustomProviderSpec},
    strings,
};
use crate::{
    composer::Editor,
    keymap::Action,
    search_list::{SearchList, edit_text},
    terminal::Key,
    ui::{FormOutcome, tr},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginContinuation {
    Close,
    ReturnToOnboarding,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProviderConnection {
    Missing,
    Saved,
    FromEnvironment(String),
    NotNeeded,
}

#[derive(Clone, Debug)]
pub struct ProviderChoice {
    pub id: String,
    pub display_name: Option<String>,
    pub method: String,
    pub key_page: Option<String>,
    pub is_login: bool,
    pub connection: ProviderConnection,
}

impl ProviderChoice {
    pub fn is_connected(&self) -> bool {
        self.connection != ProviderConnection::Missing
    }

    pub(super) fn detail(&self) -> String {
        let needs_only_a_key = self.connection == ProviderConnection::Missing && !self.is_login;
        match &self.display_name {
            Some(name) if needs_only_a_key => name.clone(),
            Some(name) => format!("{name} · {}", self.state()),
            None => self.state(),
        }
    }

    fn state(&self) -> String {
        match &self.connection {
            ProviderConnection::Missing if self.is_login => tr(strings::DETAIL_BROWSER_SIGN_IN),
            ProviderConnection::Missing => tr(strings::DETAIL_API_KEY),
            ProviderConnection::Saved => tr(strings::DETAIL_CONNECTED),
            ProviderConnection::FromEnvironment(name) => {
                t!(strings::DETAIL_FROM_ENVIRONMENT, name = name).to_string()
            }
            ProviderConnection::NotNeeded => tr(strings::DETAIL_NO_KEY),
        }
    }
}

pub enum LoginStage {
    ChooseProvider,
    EnterCredential {
        provider_id: String,
        key_page: Option<String>,
        editor: Editor,
    },
    Subscription {
        provider_id: String,
        url: String,
    },
    CustomProvider(Box<CustomProviderForm>),
}

pub enum LoginOutcome {
    Stay,
    StoreKey { provider_id: String, key: String },
    Remove { provider_id: String, method: String },
    BeginSubscription { provider_id: String, method: String },
    CreateCustomProvider(CustomProviderSpec),
    Close,
}

pub struct LoginNotice {
    pub text: String,
    pub is_error: bool,
}

pub struct LoginFlow {
    pub stage: LoginStage,
    pub providers: Vec<ProviderChoice>,
    pub list: SearchList,
    pub notice: Option<LoginNotice>,
    pub logout: bool,
    pub continuation: LoginContinuation,
    pub opened_at_provider: bool,
}

impl LoginFlow {
    pub fn log_in(providers: Vec<ProviderChoice>, continuation: LoginContinuation) -> Self {
        let labels = providers
            .iter()
            .map(|choice| format!("{} {}", choice.id, choice.detail()))
            .chain([tr(strings::ADD_CUSTOM_PROVIDER)])
            .collect();
        Self {
            stage: LoginStage::ChooseProvider,
            providers,
            list: SearchList::new(labels),
            notice: None,
            logout: false,
            continuation,
            opened_at_provider: false,
        }
    }

    pub fn log_out(providers: Vec<ProviderChoice>) -> Self {
        let providers: Vec<ProviderChoice> = providers
            .into_iter()
            .filter(|choice| choice.connection == ProviderConnection::Saved)
            .collect();
        let labels = providers.iter().map(|choice| choice.id.clone()).collect();
        Self {
            stage: LoginStage::ChooseProvider,
            providers,
            list: SearchList::new(labels),
            notice: None,
            logout: true,
            continuation: LoginContinuation::Close,
            opened_at_provider: false,
        }
    }

    pub fn handle_key(&mut self, key: Key, action: Option<Action>) -> LoginOutcome {
        self.notice = None;
        match (&mut self.stage, key) {
            (LoginStage::CustomProvider(form), _) => match form.dialog.handle_key(key) {
                FormOutcome::Submitted(values) => LoginOutcome::CreateCustomProvider(
                    CustomProviderForm::spec_from_values(&values),
                ),
                FormOutcome::Cancelled => self.go_back(),
                FormOutcome::Consumed | FormOutcome::Ignored => LoginOutcome::Stay,
            },
            (_, Key::Esc) => self.go_back(),
            (LoginStage::ChooseProvider, Key::Enter) => self.choose_selected(),
            (LoginStage::ChooseProvider, _) => {
                self.list.handle_key(key, action);
                LoginOutcome::Stay
            }
            (
                LoginStage::EnterCredential {
                    provider_id,
                    editor,
                    ..
                },
                Key::Enter,
            ) => {
                let key = editor.text().trim().to_owned();
                let provider_id = provider_id.clone();
                if key.is_empty() {
                    self.show_error(tr(strings::ERROR_EMPTY_KEY));
                    return LoginOutcome::Stay;
                }
                LoginOutcome::StoreKey { provider_id, key }
            }
            (LoginStage::EnterCredential { editor, .. }, _) => {
                edit_text(editor, key, action);
                LoginOutcome::Stay
            }
            (LoginStage::Subscription { .. }, _) => LoginOutcome::Stay,
        }
    }

    pub fn paste(&mut self, text: &str) {
        let one_line = text.replace(['\r', '\n'], "");
        match &mut self.stage {
            LoginStage::ChooseProvider => self.list.paste(&one_line),
            LoginStage::EnterCredential { editor, .. } => editor.insert(&one_line),
            LoginStage::CustomProvider(form) => {
                form.dialog.handle_paste(&one_line);
            }
            LoginStage::Subscription { .. } => {}
        }
    }

    pub fn active_editor_mut(&mut self) -> Option<&mut Editor> {
        match &mut self.stage {
            LoginStage::ChooseProvider => Some(&mut self.list.search),
            LoginStage::EnterCredential { editor, .. } => Some(editor),
            LoginStage::CustomProvider(_) | LoginStage::Subscription { .. } => None,
        }
    }

    pub fn is_signing_in(&self) -> bool {
        matches!(self.stage, LoginStage::Subscription { .. })
    }

    pub fn show_subscription(&mut self, provider_id: &str, url: &str) {
        self.stage = LoginStage::Subscription {
            provider_id: provider_id.to_owned(),
            url: url.to_owned(),
        };
    }

    pub fn show_error(&mut self, text: String) {
        self.notice = Some(LoginNotice {
            text,
            is_error: true,
        });
    }

    fn go_back(&mut self) -> LoginOutcome {
        if self.opened_at_provider || matches!(self.stage, LoginStage::ChooseProvider) {
            return LoginOutcome::Close;
        }
        self.stage = LoginStage::ChooseProvider;
        LoginOutcome::Stay
    }

    fn choose_selected(&mut self) -> LoginOutcome {
        let Some(index) = self.list.selection.selected_index() else {
            return LoginOutcome::Stay;
        };
        let Some(choice) = self.providers.get(index) else {
            self.stage = LoginStage::CustomProvider(Box::default());
            return LoginOutcome::Stay;
        };
        let provider_id = choice.id.clone();
        let method = choice.method.clone();
        if self.logout {
            return LoginOutcome::Remove {
                provider_id,
                method,
            };
        }
        if choice.connection == ProviderConnection::NotNeeded {
            self.notice = Some(LoginNotice {
                text: t!(strings::KEY_NOT_NEEDED, provider = provider_id).to_string(),
                is_error: false,
            });
            return LoginOutcome::Stay;
        }
        if choice.is_login {
            return LoginOutcome::BeginSubscription {
                provider_id,
                method,
            };
        }
        let key_page = choice.key_page.clone();
        self.stage = LoginStage::EnterCredential {
            provider_id,
            key_page,
            editor: Editor::new(),
        };
        LoginOutcome::Stay
    }
}
