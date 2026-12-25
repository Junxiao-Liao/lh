use std::collections::{BTreeMap, BTreeSet};

use lh_core::api::config::WriteScope;
use lh_core::api::extensions::{
    ConfigKeyDecl, ConfigValidationIssue, ExtensionActivationSource, SecretDecl,
    validate_config_field_value, validate_extension_config,
};
use rust_i18n::t;

use super::ExtensionDrawerState;
use crate::config::{
    mcp_servers::{McpServerChange, McpServerList},
    strings,
};

#[derive(Clone, Debug)]
pub struct ExtensionConfigApply {
    pub name: String,
    pub scope: WriteScope,
    pub source_kind: ExtensionActivationSource,
    pub enabled: bool,
    pub write_enabled: bool,
    pub config_changes: Vec<(String, Option<String>)>,
    pub secret_changes: Vec<(String, String)>,
    pub mcp_server_changes: Vec<McpServerChange>,
    pub validation_warning: Option<String>,
}

impl ExtensionConfigApply {
    pub fn has_changes(&self) -> bool {
        self.write_enabled
            || !self.config_changes.is_empty()
            || !self.secret_changes.is_empty()
            || !self.mcp_server_changes.is_empty()
    }
}

impl ExtensionDrawerState {
    pub fn field_error(&self, key: &str) -> Option<String> {
        let decl = self.config_keys.iter().find(|decl| decl.name == key)?;
        validate_config_field_value(decl, value_or_empty(&self.config_values, key)).err()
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
        self.validation_note = self
            .kept_disabled_note()
            .or_else(|| self.unsaved_values_note())
            .or_else(|| {
                joined_messages(&self.validation_issues()).map(|issues| {
                    t!(
                        strings::EXT_VALIDATION_NOTE,
                        name = self.extension_name.as_str(),
                        issues = issues
                    )
                    .to_string()
                })
            });
    }

    fn kept_disabled_note(&self) -> Option<String> {
        if self.initial_enabled || !self.enabled {
            return None;
        }
        joined_messages(&self.validation_issues()).map(|issues| {
            t!(
                strings::EXT_KEPT_DISABLED_NOTE,
                name = self.extension_name.as_str(),
                issues = issues
            )
            .to_string()
        })
    }

    fn unsaved_values_note(&self) -> Option<String> {
        let messages: Vec<String> = self
            .edited_values()
            .filter_map(|(decl, value)| {
                let error = validate_config_field_value(decl, value).err()?;
                let field = decl.label.as_deref().unwrap_or(&decl.name);
                Some(t!(strings::EXT_VALUE_NOT_SAVED, field = field, error = error).to_string())
            })
            .collect();
        (!messages.is_empty()).then(|| messages.join("; "))
    }

    fn edited_values(&self) -> impl Iterator<Item = (&ConfigKeyDecl, &str)> {
        self.config_keys.iter().filter_map(|decl| {
            let initial = value_or_empty(&self.initial_config_values, &decl.name);
            let current = value_or_empty(&self.config_values, &decl.name);
            (current != initial).then_some((decl, current))
        })
    }

    fn incomplete_servers_note(&self) -> Option<String> {
        let names = self.mcp_servers.as_ref()?.incomplete_names();
        (!names.is_empty())
            .then(|| t!(strings::MCP_INCOMPLETE_NOTE, names = names.join(", ")).to_string())
    }

    pub fn finish_on_exit(self) -> Option<ExtensionConfigApply> {
        let kept_disabled_note = self.kept_disabled_note();
        let write_enabled = self.enabled != self.initial_enabled && kept_disabled_note.is_none();
        let warnings: Vec<String> = kept_disabled_note
            .or_else(|| self.unsaved_values_note())
            .into_iter()
            .chain(self.incomplete_servers_note())
            .collect();
        let config_changes = self
            .edited_values()
            .filter(|(decl, value)| validate_config_field_value(decl, value).is_ok())
            .map(|(decl, value)| {
                let is_removed = value.trim().is_empty() && decl.default.is_none();
                (decl.name.clone(), (!is_removed).then(|| value.to_owned()))
            })
            .collect();
        let mcp_server_changes = self
            .mcp_servers
            .as_ref()
            .map_or_default(McpServerList::changes);
        let apply = ExtensionConfigApply {
            name: self.extension_name,
            scope: self.scope,
            source_kind: self.source_kind,
            enabled: self.enabled,
            write_enabled,
            config_changes,
            secret_changes: self.secret_values.into_iter().collect(),
            mcp_server_changes,
            validation_warning: (!warnings.is_empty()).then(|| warnings.join("; ")),
        };
        (apply.has_changes() || apply.validation_warning.is_some()).then_some(apply)
    }
}

fn joined_messages(issues: &[ConfigValidationIssue]) -> Option<String> {
    (!issues.is_empty()).then(|| {
        issues
            .iter()
            .map(|issue| issue.message.as_str())
            .collect::<Vec<_>>()
            .join("; ")
    })
}

fn value_or_empty<'a>(values: &'a BTreeMap<String, String>, name: &str) -> &'a str {
    values.get(name).map_or("", String::as_str)
}
