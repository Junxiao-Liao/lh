mod exit;
mod servers;

use std::collections::BTreeMap;

use lh_core::api::config::WriteScope;
use lh_core::api::extensions::{ConfigKeyDecl, ExtensionActivationSource};
use lh_core::api::mcp::McpServerConfig;

pub use self::exit::ExtensionConfigApply;
use super::{
    extension_view::{ExtensionSecretSummary, ExtensionSummary},
    mcp_servers::McpServerList,
};
use crate::composer::Editor;

#[derive(Clone, Debug)]
pub enum ExtensionDrawerField {
    Enabled,
    ConfigBool { decl: ConfigKeyDecl },
    ConfigEnum { decl: ConfigKeyDecl },
    ConfigText { decl: ConfigKeyDecl },
    Secret { secret: ExtensionSecretSummary },
    McpServer { index: usize },
    AddMcpServer,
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
    pub mcp_servers: Option<McpServerList>,
}

impl ExtensionDrawerState {
    pub fn from_summary(
        ext: &ExtensionSummary,
        scope: WriteScope,
        saved_servers: &[McpServerConfig],
    ) -> Self {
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
            mcp_servers: ext
                .manages_mcp_servers()
                .then(|| McpServerList::from_saved(saved_servers)),
        };
        drawer.refresh_server_rows();
        drawer.refresh_validation_note();
        drawer
    }

    pub fn is_editing_text(&self) -> bool {
        self.editor.is_some()
    }

    pub fn is_editing_masked(&self) -> bool {
        self.editor.is_some()
            && !self.server_form_is_open()
            && matches!(
                self.fields.get(self.focused_field),
                Some(ExtensionDrawerField::Secret { .. })
            )
    }

    fn focused_row_and_count(&mut self) -> Option<(&mut usize, usize)> {
        if self.editor.is_some() {
            return None;
        }
        let Some(servers) = &mut self.mcp_servers else {
            return Some((&mut self.focused_field, self.fields.len()));
        };
        let form_field_count = servers.form_fields().len();
        Some(match &mut servers.form {
            Some(form) => (&mut form.focused_field, form_field_count),
            None => (&mut self.focused_field, self.fields.len()),
        })
    }

    pub fn move_up(&mut self) {
        if let Some((focused, count)) = self.focused_row_and_count() {
            *focused = focused
                .checked_sub(1)
                .unwrap_or_else(|| count.saturating_sub(1));
        }
    }

    pub fn move_down(&mut self) {
        if let Some((focused, count)) = self.focused_row_and_count() {
            *focused = if *focused + 1 < count {
                *focused + 1
            } else {
                0
            };
        }
    }

    pub fn move_home(&mut self) {
        if let Some((focused, _)) = self.focused_row_and_count() {
            *focused = 0;
        }
    }

    pub fn move_end(&mut self) {
        if let Some((focused, count)) = self.focused_row_and_count() {
            *focused = count.saturating_sub(1);
        }
    }

    pub fn focus_clicked_row(&mut self, row: usize) -> bool {
        self.focused_row_and_count()
            .is_some_and(|(focused, count)| {
                let was_focused = *focused == row;
                *focused = row.min(count.saturating_sub(1));
                was_focused
            })
    }

    pub fn step_value(&mut self, forward: bool) -> bool {
        if self.editor.is_some() {
            return false;
        }
        if self.server_form_is_open() {
            return self.step_server_form_value();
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
                let current = self
                    .config_values
                    .get(&decl.name)
                    .map_or("", String::as_str);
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
            ExtensionDrawerField::McpServer { index } => {
                self.toggle_server(index);
                true
            }
            ExtensionDrawerField::ConfigText { .. }
            | ExtensionDrawerField::Secret { .. }
            | ExtensionDrawerField::AddMcpServer => false,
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
        if self.server_form_is_open() {
            self.activate_server_form_field();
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
            ExtensionDrawerField::McpServer { index } => self.open_server(index),
            ExtensionDrawerField::AddMcpServer => self.add_server(),
        }
    }

    pub fn confirm_field_edit(&mut self) {
        let Some(editor) = self.editor.take() else {
            return;
        };
        let value = editor.text();
        if self.server_form_is_open() {
            self.set_server_form_text(&value);
            return;
        }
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

    pub fn close_inner_layer(&mut self) -> bool {
        self.editor.take().is_some() || self.close_server_form()
    }

    pub fn is_bool_on(&self, key: &str) -> bool {
        self.config_values.get(key).is_some_and(|raw| {
            matches!(
                raw.trim().to_ascii_lowercase().as_str(),
                "true" | "1" | "yes" | "on"
            )
        })
    }
}
