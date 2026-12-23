use lh_core::api::config::WriteScope;
use lh_core::api::extensions::{InstallScope, StarterExtensionSpec};

use crate::{
    login::{CustomProviderForm, CustomProviderSpec},
    selection::Selection,
    terminal::Key,
    ui::{FormDialog, FormFieldError, FormFieldSpec, FormOutcome, FormSpec, FormValues},
};

use super::strings;

#[derive(Clone, Debug)]
pub enum ExtensionSetupContinuation {
    Close,
    ReturnToOnboarding,
    ReturnToConfig {
        route: crate::config::ConfigRoute,
        scope: WriteScope,
        onboarding_entry_page: Option<crate::config::ConfigPageId>,
    },
}

#[derive(Clone, Debug)]
pub enum ExtensionSetupStage {
    Menu,
    CustomProvider(Box<CustomProviderForm>),
    StarterLua(Box<FormDialog>),
    Install(Box<FormDialog>),
}

#[derive(Clone, Debug)]
pub enum ExtensionSetupOutcome {
    None,
    Close,
    CreateCustomProvider(CustomProviderSpec),
    CreateStarter {
        spec: StarterExtensionSpec,
        scope: InstallScope,
    },
    Install {
        source: String,
        scope: InstallScope,
    },
    OpenAiAuthoring,
}

#[derive(Clone, Debug)]
pub struct ExtensionSetupFlow {
    pub stage: ExtensionSetupStage,
    pub selection: Selection,
    pub continuation: ExtensionSetupContinuation,
    pub status_message: Option<(String, bool)>,
}

impl ExtensionSetupFlow {
    pub fn new(continuation: ExtensionSetupContinuation) -> Self {
        Self {
            stage: ExtensionSetupStage::Menu,
            selection: Selection::new(vec![
                rust_i18n::t!(strings::MENU_CUSTOM_PROVIDER).to_string(),
                rust_i18n::t!(strings::MENU_STARTER_LUA).to_string(),
                rust_i18n::t!(strings::MENU_INSTALL).to_string(),
                rust_i18n::t!(strings::MENU_AI_AUTHORING).to_string(),
            ]),
            continuation,
            status_message: None,
        }
    }

    pub fn handle_paste(&mut self, text: &str) {
        if let Some(dialog) = self.active_form_dialog() {
            dialog.handle_paste(text);
        }
    }

    pub fn active_form_dialog(&mut self) -> Option<&mut FormDialog> {
        match &mut self.stage {
            ExtensionSetupStage::CustomProvider(form) => Some(&mut form.dialog),
            ExtensionSetupStage::StarterLua(dialog) | ExtensionSetupStage::Install(dialog) => {
                Some(dialog.as_mut())
            }
            ExtensionSetupStage::Menu => None,
        }
    }

    pub fn form_dialog(&self) -> Option<&FormDialog> {
        match &self.stage {
            ExtensionSetupStage::CustomProvider(form) => Some(&form.dialog),
            ExtensionSetupStage::StarterLua(dialog) | ExtensionSetupStage::Install(dialog) => {
                Some(dialog.as_ref())
            }
            ExtensionSetupStage::Menu => None,
        }
    }

    pub fn handle_key(&mut self, key: Key) -> ExtensionSetupOutcome {
        self.status_message = None;
        match &mut self.stage {
            ExtensionSetupStage::Menu => match key {
                Key::Esc => ExtensionSetupOutcome::Close,
                Key::Up => {
                    self.selection.move_up();
                    ExtensionSetupOutcome::None
                }
                Key::Down => {
                    self.selection.move_down();
                    ExtensionSetupOutcome::None
                }
                Key::Enter => self.open_selected(),
                _ => ExtensionSetupOutcome::None,
            },
            ExtensionSetupStage::CustomProvider(form) => match form.dialog.handle_key(key) {
                FormOutcome::Submitted(values) => ExtensionSetupOutcome::CreateCustomProvider(
                    CustomProviderForm::spec_from_values(&values),
                ),
                FormOutcome::Cancelled => {
                    self.stage = ExtensionSetupStage::Menu;
                    ExtensionSetupOutcome::None
                }
                FormOutcome::Consumed | FormOutcome::Ignored => ExtensionSetupOutcome::None,
            },
            ExtensionSetupStage::StarterLua(dialog) => match dialog.handle_key(key) {
                FormOutcome::Submitted(values) => starter_outcome(&values),
                FormOutcome::Cancelled => {
                    self.stage = ExtensionSetupStage::Menu;
                    ExtensionSetupOutcome::None
                }
                FormOutcome::Consumed | FormOutcome::Ignored => ExtensionSetupOutcome::None,
            },
            ExtensionSetupStage::Install(dialog) => match dialog.handle_key(key) {
                FormOutcome::Submitted(values) => install_outcome(&values),
                FormOutcome::Cancelled => {
                    self.stage = ExtensionSetupStage::Menu;
                    ExtensionSetupOutcome::None
                }
                FormOutcome::Consumed | FormOutcome::Ignored => ExtensionSetupOutcome::None,
            },
        }
    }

    fn open_selected(&mut self) -> ExtensionSetupOutcome {
        match self.selection.selected_index().unwrap_or(0) {
            0 => {
                self.stage = ExtensionSetupStage::CustomProvider(Box::default());
                ExtensionSetupOutcome::None
            }
            1 => {
                self.stage = ExtensionSetupStage::StarterLua(Box::new(starter_dialog()));
                ExtensionSetupOutcome::None
            }
            2 => {
                self.stage = ExtensionSetupStage::Install(Box::new(install_dialog()));
                ExtensionSetupOutcome::None
            }
            _ => ExtensionSetupOutcome::OpenAiAuthoring,
        }
    }
}

fn text(values: &FormValues, id: &str) -> String {
    values.text(id).unwrap_or_default().trim().to_owned()
}

fn scope_choice(values: &FormValues) -> InstallScope {
    if values.choice("scope") == Some("project") {
        InstallScope::Project
    } else {
        InstallScope::User
    }
}

fn starter_dialog() -> FormDialog {
    let kind_options = [
        ("tool".to_owned(), "tool".to_owned()),
        ("command".to_owned(), "command".to_owned()),
        ("hook".to_owned(), "hook".to_owned()),
    ];
    let scope_options = [
        ("user".to_owned(), "user".to_owned()),
        ("project".to_owned(), "project".to_owned()),
    ];
    let fields = vec![
        FormFieldSpec::text("name", &rust_i18n::t!(strings::FIELD_NAME), true),
        FormFieldSpec::choice_with_labels(
            "kind",
            &rust_i18n::t!(strings::FIELD_KIND),
            &kind_options,
        )
        .with_default("tool"),
        FormFieldSpec::text("version", &rust_i18n::t!(strings::FIELD_VERSION), false)
            .with_default("0.1.0")
            .with_placeholder("0.1.0"),
        FormFieldSpec::text(
            "description",
            &rust_i18n::t!(strings::FIELD_DESCRIPTION),
            false,
        )
        .with_placeholder(&rust_i18n::t!(strings::PLACEHOLDER_DESCRIPTION)),
        FormFieldSpec::multi_toggle(
            "primitives",
            &rust_i18n::t!(strings::FIELD_PRIMITIVES),
            &["exec", "fetch", "read-file", "write-file", "log", "time"],
        ),
        FormFieldSpec::choice_with_labels(
            "scope",
            &rust_i18n::t!(strings::FIELD_SCOPE),
            &scope_options,
        )
        .with_default("user"),
    ];
    FormDialog::new(FormSpec::new(
        &rust_i18n::t!(strings::STARTER_TITLE),
        &rust_i18n::t!(strings::STARTER_SUBMIT),
        fields,
    ))
}

fn starter_outcome(values: &FormValues) -> ExtensionSetupOutcome {
    let mut spec = StarterExtensionSpec::named(text(values, "name"));
    spec.kind = values.choice("kind").unwrap_or("tool").to_owned();
    spec.version = text(values, "version");
    spec.description = text(values, "description");
    spec.primitives = values
        .enabled_options("primitives")
        .iter()
        .map(|item| (*item).to_owned())
        .collect();
    ExtensionSetupOutcome::CreateStarter {
        spec,
        scope: scope_choice(values),
    }
}

fn install_dialog() -> FormDialog {
    let scope_options = [
        ("user".to_owned(), "user".to_owned()),
        ("project".to_owned(), "project".to_owned()),
    ];
    let fields = vec![
        FormFieldSpec::text("source", &rust_i18n::t!(strings::FIELD_SOURCE), true)
            .with_placeholder(&rust_i18n::t!(strings::PLACEHOLDER_SOURCE)),
        FormFieldSpec::choice_with_labels(
            "scope",
            &rust_i18n::t!(strings::FIELD_SCOPE),
            &scope_options,
        )
        .with_default("user"),
    ];
    FormDialog::new(
        FormSpec::new(
            &rust_i18n::t!(strings::INSTALL_TITLE),
            &rust_i18n::t!(strings::INSTALL_SUBMIT),
            fields,
        )
        .with_validator(|values| {
            if text(values, "source").is_empty() {
                vec![FormFieldError {
                    field_id: "source".to_owned(),
                    message: rust_i18n::t!(strings::ERROR_SOURCE).to_string(),
                }]
            } else {
                Vec::new()
            }
        }),
    )
}

fn install_outcome(values: &FormValues) -> ExtensionSetupOutcome {
    ExtensionSetupOutcome::Install {
        source: text(values, "source"),
        scope: scope_choice(values),
    }
}
