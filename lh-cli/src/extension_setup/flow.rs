use lh_core::api::config::WriteScope;
use lh_core::api::extensions::{InstallScope, StarterExtensionSpec};

use crate::{
    ext::write_to_install_scope,
    login::{CustomProviderForm, CustomProviderSpec},
    selection::Selection,
    terminal::Key,
    ui::{
        FormDialog, FormFieldError, FormFieldSpec, FormOutcome, FormSpec, FormValues, RowMove, tr,
    },
};

use super::strings;

pub(super) const MENU: [(&str, &str); 4] = [
    (
        strings::MENU_CUSTOM_PROVIDER,
        strings::ABOUT_CUSTOM_PROVIDER,
    ),
    (strings::MENU_STARTER_LUA, strings::ABOUT_STARTER_LUA),
    (strings::MENU_INSTALL, strings::ABOUT_INSTALL),
    (strings::MENU_AI_AUTHORING, strings::ABOUT_AI_AUTHORING),
];

#[derive(Clone, Debug)]
pub enum ExtensionSetupContinuation {
    ReturnToOnboarding,
    ReturnToConfig {
        route: crate::config::ConfigRoute,
        scope: WriteScope,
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
    pub scope: WriteScope,
    pub continuation: ExtensionSetupContinuation,
    pub status_message: Option<(String, bool)>,
}

impl ExtensionSetupFlow {
    pub fn new(continuation: ExtensionSetupContinuation) -> Self {
        Self {
            stage: ExtensionSetupStage::Menu,
            selection: Selection::new(MENU.iter().map(|(name, _)| tr(name)).collect()),
            scope: WriteScope::Global,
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

    pub fn has_scope(&self) -> bool {
        matches!(
            self.stage,
            ExtensionSetupStage::StarterLua(_) | ExtensionSetupStage::Install(_)
        )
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
        if key == Key::Ctrl('s') && self.has_scope() {
            self.scope = self.scope.other();
            return ExtensionSetupOutcome::None;
        }
        if let Some(movement) = RowMove::from_key(key)
            && matches!(self.stage, ExtensionSetupStage::Menu)
        {
            let selected = self.selection.selected_position();
            let row = movement.applied(selected, self.selection.len());
            self.selection.select_position(row);
            return ExtensionSetupOutcome::None;
        }
        match &mut self.stage {
            ExtensionSetupStage::Menu => match key {
                Key::Esc => ExtensionSetupOutcome::Close,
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
                FormOutcome::Submitted(values) => starter_outcome(&values, self.scope),
                FormOutcome::Cancelled => {
                    self.stage = ExtensionSetupStage::Menu;
                    ExtensionSetupOutcome::None
                }
                FormOutcome::Consumed | FormOutcome::Ignored => ExtensionSetupOutcome::None,
            },
            ExtensionSetupStage::Install(dialog) => match dialog.handle_key(key) {
                FormOutcome::Submitted(values) => ExtensionSetupOutcome::Install {
                    source: text(&values, "source"),
                    scope: write_to_install_scope(self.scope),
                },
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

fn starter_dialog() -> FormDialog {
    let kind_options = [
        ("tool".to_owned(), "tool".to_owned()),
        ("command".to_owned(), "command".to_owned()),
        ("hook".to_owned(), "hook".to_owned()),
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
            .with_default("0.1.0"),
        FormFieldSpec::text(
            "description",
            &rust_i18n::t!(strings::FIELD_DESCRIPTION),
            false,
        )
        .with_default(&rust_i18n::t!(strings::DEFAULT_DESCRIPTION)),
        FormFieldSpec::multi_toggle(
            "primitives",
            &rust_i18n::t!(strings::FIELD_PRIMITIVES),
            &["exec", "fetch", "read-file", "write-file", "log", "time"],
        ),
    ];
    FormDialog::new(FormSpec::new(
        &rust_i18n::t!(strings::STARTER_TITLE),
        &rust_i18n::t!(strings::STARTER_SUBMIT),
        fields,
    ))
}

fn starter_outcome(values: &FormValues, scope: WriteScope) -> ExtensionSetupOutcome {
    let mut spec = StarterExtensionSpec::named(text(values, "name"));
    values
        .choice("kind")
        .unwrap_or("tool")
        .clone_into(&mut spec.kind);
    spec.version = text(values, "version");
    spec.description = text(values, "description");
    spec.primitives = values
        .enabled_options("primitives")
        .iter()
        .map(|item| (*item).to_owned())
        .collect();
    ExtensionSetupOutcome::CreateStarter {
        spec,
        scope: write_to_install_scope(scope),
    }
}

fn install_dialog() -> FormDialog {
    let fields = vec![
        FormFieldSpec::text("source", &rust_i18n::t!(strings::FIELD_SOURCE), true)
            .with_placeholder(&rust_i18n::t!(strings::PLACEHOLDER_SOURCE)),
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
