use std::collections::{BTreeMap, BTreeSet};

use lh_core::api::config::WriteScope;
use lh_core::api::extensions::{
    ConfigKeyDecl, ConfigValidationIssue, ExtensionActivationSource, SecretDecl,
    validate_config_field_value, validate_extension_config,
};
use rust_i18n::t;

use super::extension_view::{ExtensionSecretSummary, ExtensionSummary};
use crate::composer::Editor;

#[derive(Clone, Debug)]
pub struct ExtensionConfigApply {
    pub name: String,
    pub scope: WriteScope,
    pub source_kind: ExtensionActivationSource,
    pub enabled: bool,
    pub write_enabled: bool,
    pub config_changes: Vec<(String, Option<String>)>,
    pub secret_changes: Vec<(String, String)>,
    pub validation_warning: Option<String>,
}

#[derive(Clone, Debug)]
pub enum ExtensionDrawerField {
    Enabled,
    ConfigBool { decl: ConfigKeyDecl },
    ConfigEnum { decl: ConfigKeyDecl },
    ConfigText { decl: ConfigKeyDecl },
    Secret { secret: ExtensionSecretSummary },
}

#[derive(Clone, Debug)]
pub struct ExtensionDrawerState {
    pub extension_name: String,
    pub version: String,
    pub description: Option<String>,
    pub source_label: String,
    pub source_kind: ExtensionActivationSource,
    pub scope: WriteScope,
    pub initial_enabled: bool,
    pub enabled: bool,
    pub config_keys: Vec<ConfigKeyDecl>,
    pub secrets: Vec<ExtensionSecretSummary>,
    pub initial_config_values: BTreeMap<String, String>,
    pub config_values: BTreeMap<String, String>,
    pub secret_values: BTreeMap<String, String>,
    pub fields: Vec<ExtensionDrawerField>,
    pub focused_field: usize,
    pub editor: Option<Editor>,
    pub validation_note: Option<String>,
}

impl ExtensionDrawerState {
    pub fn from_summary(ext: &ExtensionSummary, scope: WriteScope) -> Self {
        let mut initial_config_values = BTreeMap::new();
        let mut config_values = BTreeMap::new();
        let mut fields = vec![ExtensionDrawerField::Enabled];

        for decl in &ext.config_keys {
            let value = ext
                .config_values
                .get(&decl.name)
                .cloned()
                .or_else(|| decl.default.clone())
                .unwrap_or_default();
            initial_config_values.insert(decl.name.clone(), value.clone());
            config_values.insert(decl.name.clone(), value);
            let field = match decl.value_type.as_str() {
                "bool" | "boolean" => ExtensionDrawerField::ConfigBool { decl: decl.clone() },
                "enum" => ExtensionDrawerField::ConfigEnum { decl: decl.clone() },
                _ => ExtensionDrawerField::ConfigText { decl: decl.clone() },
            };
            fields.push(field);
        }

        for secret in &ext.secrets {
            fields.push(ExtensionDrawerField::Secret {
                secret: secret.clone(),
            });
        }

        let mut drawer = Self {
            extension_name: ext.name.clone(),
            version: ext.version.clone(),
            description: ext.description.clone(),
            source_label: ext.source_label.clone(),
            source_kind: ext.activation_source(),
            scope,
            initial_enabled: ext.enabled,
            enabled: ext.enabled,
            config_keys: ext.config_keys.clone(),
            secrets: ext.secrets.clone(),
            initial_config_values,
            config_values,
            secret_values: BTreeMap::new(),
            fields,
            focused_field: 0,
            editor: None,
            validation_note: None,
        };
        drawer.refresh_validation_note();
        drawer
    }

    pub fn is_editing_text(&self) -> bool {
        self.editor.is_some()
    }

    pub fn is_editing_masked(&self) -> bool {
        self.editor.is_some()
            && matches!(
                self.fields.get(self.focused_field),
                Some(ExtensionDrawerField::Secret { .. })
            )
    }

    pub fn move_up(&mut self) {
        if self.editor.is_some() || self.fields.is_empty() {
            return;
        }
        self.focused_field = self
            .focused_field
            .checked_sub(1)
            .unwrap_or(self.fields.len() - 1);
    }

    pub fn move_down(&mut self) {
        if self.editor.is_some() || self.fields.is_empty() {
            return;
        }
        self.focused_field = (self.focused_field + 1) % self.fields.len();
    }

    pub fn move_home(&mut self) {
        if self.editor.is_none() {
            self.focused_field = 0;
        }
    }

    pub fn move_end(&mut self) {
        if self.editor.is_none() && !self.fields.is_empty() {
            self.focused_field = self.fields.len() - 1;
        }
    }

    pub fn step_value(&mut self, forward: bool) -> bool {
        if self.editor.is_some() {
            return false;
        }
        let Some(field) = self.fields.get(self.focused_field).cloned() else {
            return false;
        };
        match field {
            ExtensionDrawerField::Enabled => {
                self.enabled = !self.enabled;
                self.refresh_validation_note();
                true
            }
            ExtensionDrawerField::ConfigBool { decl } => {
                let current = self.is_bool_on(&decl.name);
                self.config_values
                    .insert(decl.name, if current { "false" } else { "true" }.to_owned());
                self.refresh_validation_note();
                true
            }
            ExtensionDrawerField::ConfigEnum { decl } => {
                if decl.options.is_empty() {
                    return false;
                }
                let current = value_of(&self.config_values, &decl.name);
                let position = decl
                    .options
                    .iter()
                    .position(|option| option == current)
                    .unwrap_or(0);
                let next = if forward {
                    (position + 1) % decl.options.len()
                } else {
                    position.checked_sub(1).unwrap_or(decl.options.len() - 1)
                };
                if let Some(value) = decl.options.get(next) {
                    self.config_values.insert(decl.name, value.clone());
                }
                self.refresh_validation_note();
                true
            }
            _ => false,
        }
    }

    pub fn toggle_space(&mut self) {
        let _ = self.step_value(true);
    }

    pub fn activate_field(&mut self) {
        if self.editor.is_some() {
            self.confirm_field_edit();
            return;
        }
        let Some(field) = self.fields.get(self.focused_field).cloned() else {
            return;
        };
        match field {
            ExtensionDrawerField::Enabled
            | ExtensionDrawerField::ConfigBool { .. }
            | ExtensionDrawerField::ConfigEnum { .. } => {
                let _ = self.step_value(true);
            }
            ExtensionDrawerField::ConfigText { decl } => {
                let mut editor = Editor::new();
                if let Some(current) = self.config_values.get(&decl.name) {
                    editor.set_text(current);
                }
                self.editor = Some(editor);
            }
            ExtensionDrawerField::Secret { .. } => {
                self.editor = Some(Editor::new());
            }
        }
    }

    pub fn confirm_field_edit(&mut self) {
        let Some(editor) = self.editor.take() else {
            return;
        };
        let value = editor.text();
        let Some(field) = self.fields.get(self.focused_field).cloned() else {
            return;
        };
        match field {
            ExtensionDrawerField::ConfigText { decl } => {
                self.config_values.insert(decl.name, value);
            }
            ExtensionDrawerField::Secret { secret } => {
                let trimmed = value.trim();
                if !trimmed.is_empty() {
                    self.secret_values.insert(secret.name, trimmed.to_owned());
                }
            }
            _ => {}
        }
        self.refresh_validation_note();
    }

    pub fn cancel_field_edit(&mut self) -> bool {
        self.editor.take().is_some()
    }

    pub fn is_bool_on(&self, key: &str) -> bool {
        self.config_values.get(key).is_some_and(|raw| {
            matches!(
                raw.trim().to_ascii_lowercase().as_str(),
                "true" | "1" | "yes" | "on"
            )
        })
    }

    pub fn field_error(&self, key: &str) -> Option<String> {
        let decl = self.config_keys.iter().find(|decl| decl.name == key)?;
        validate_config_field_value(decl, value_of(&self.config_values, key)).err()
    }

    pub fn secret_configured_after_edits(&self, name: &str) -> bool {
        self.secret_values.contains_key(name)
            || self
                .secrets
                .iter()
                .find(|secret| secret.name == name)
                .is_some_and(|secret| secret.configured)
    }

    pub fn validation_issues(&self) -> Vec<ConfigValidationIssue> {
        let secret_decls: Vec<SecretDecl> = self
            .secrets
            .iter()
            .map(|secret| SecretDecl {
                name: secret.name.clone(),
                label: secret.label.clone(),
                required: secret.required,
                env_var: Some(secret.env_var.clone()),
                hosts: Vec::new(),
                description: secret.description.clone(),
            })
            .collect();
        let configured: BTreeSet<String> = self
            .secrets
            .iter()
            .filter(|secret| secret.configured || self.secret_values.contains_key(&secret.name))
            .map(|secret| secret.name.clone())
            .collect();
        validate_extension_config(
            &self.config_keys,
            &secret_decls,
            &self.config_values,
            &configured,
        )
    }

    pub fn refresh_validation_note(&mut self) {
        let issues = self.validation_issues();
        if issues.is_empty() {
            self.validation_note = None;
            return;
        }
        let joined = issues
            .iter()
            .map(|issue| issue.message.as_str())
            .collect::<Vec<_>>()
            .join("; ");
        if self.enabled && !self.initial_enabled {
            self.validation_note = Some(
                t!(
                    super::strings::EXT_KEPT_DISABLED_NOTE,
                    name = self.extension_name.as_str(),
                    issues = joined.as_str()
                )
                .to_string(),
            );
        } else {
            self.validation_note = Some(
                t!(
                    super::strings::EXT_VALIDATION_NOTE,
                    name = self.extension_name.as_str(),
                    issues = joined.as_str()
                )
                .to_string(),
            );
        }
    }

    pub fn finish_on_exit(self) -> Option<ExtensionConfigApply> {
        let kept_disabled =
            self.enabled && !self.initial_enabled && !self.validation_issues().is_empty();
        let enabled = self.enabled && !kept_disabled;
        let write_enabled = enabled != self.initial_enabled;
        let validation_warning = if kept_disabled {
            self.validation_note.clone()
        } else {
            self.rejected_edits_note()
        };
        let config_changes = self.accepted_edits();
        if !write_enabled
            && config_changes.is_empty()
            && self.secret_values.is_empty()
            && validation_warning.is_none()
        {
            return None;
        }
        Some(ExtensionConfigApply {
            name: self.extension_name,
            scope: self.scope,
            source_kind: self.source_kind,
            enabled,
            write_enabled,
            config_changes,
            secret_changes: self.secret_values.into_iter().collect(),
            validation_warning,
        })
    }

    fn edited_values(&self) -> impl Iterator<Item = (&ConfigKeyDecl, &str)> {
        self.config_keys.iter().filter_map(|decl| {
            let initial = value_of(&self.initial_config_values, &decl.name);
            let current = value_of(&self.config_values, &decl.name);
            (current != initial).then_some((decl, current))
        })
    }

    fn accepted_edits(&self) -> Vec<(String, Option<String>)> {
        self.edited_values()
            .filter(|(decl, value)| validate_config_field_value(decl, value).is_ok())
            .map(|(decl, value)| {
                let resets = value.trim().is_empty() && decl.default.is_none();
                (decl.name.clone(), (!resets).then(|| value.to_owned()))
            })
            .collect()
    }

    fn rejected_edits_note(&self) -> Option<String> {
        let rejected: Vec<String> = self
            .edited_values()
            .filter_map(|(decl, value)| {
                let reason = validate_config_field_value(decl, value).err()?;
                Some(
                    t!(
                        super::strings::EXT_VALUE_NOT_SAVED,
                        name = self.extension_name.as_str(),
                        key = decl.name.as_str(),
                        reason = reason.as_str()
                    )
                    .to_string(),
                )
            })
            .collect();
        (!rejected.is_empty()).then(|| rejected.join("; "))
    }
}

fn value_of<'a>(values: &'a BTreeMap<String, String>, key: &str) -> &'a str {
    values.get(key).map_or("", String::as_str)
}
