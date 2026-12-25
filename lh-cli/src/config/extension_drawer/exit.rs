use std::collections::BTreeSet;

use lh_core::api::config::WriteScope;
use lh_core::api::extensions::{
    ConfigValidationIssue, ExtensionActivationSource, SecretDecl, validate_config_field_value,
    validate_extension_config,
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
        let value = self.config_values.get(key).map_or("", String::as_str);
        validate_config_field_value(decl, value).err()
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
                    strings::EXT_KEPT_DISABLED_NOTE,
                    name = self.extension_name.as_str(),
                    issues = joined.as_str()
                )
                .to_string(),
            );
        } else {
            self.validation_note = Some(
                t!(
                    strings::EXT_VALIDATION_NOTE,
                    name = self.extension_name.as_str(),
                    issues = joined.as_str()
                )
                .to_string(),
            );
        }
    }

    pub fn finish_on_exit(self) -> Option<ExtensionConfigApply> {
        let issues = self.validation_issues();
        let mut config_changes = Vec::new();
        for decl in &self.config_keys {
            let initial = self
                .initial_config_values
                .get(&decl.name)
                .map_or("", String::as_str);
            let current = self
                .config_values
                .get(&decl.name)
                .map_or("", String::as_str);
            if current != initial && validate_config_field_value(decl, current).is_ok() {
                let value = if current.trim().is_empty() && decl.default.is_none() {
                    None
                } else {
                    Some(current.to_owned())
                };
                config_changes.push((decl.name.clone(), value));
            }
        }
        let secret_changes: Vec<(String, String)> = self.secret_values.into_iter().collect();
        let mcp_server_changes = self
            .mcp_servers
            .as_ref()
            .map_or_default(McpServerList::changes);
        let incomplete_servers = self
            .mcp_servers
            .as_ref()
            .map_or_default(McpServerList::incomplete_names);
        let incomplete_servers_note = (!incomplete_servers.is_empty()).then(|| {
            t!(
                strings::MCP_INCOMPLETE_NOTE,
                names = incomplete_servers.join(", ")
            )
            .to_string()
        });

        let (final_enabled, write_enabled, validation_warning) =
            if self.enabled && !issues.is_empty() {
                let joined = issues
                    .iter()
                    .map(|issue| issue.message.as_str())
                    .collect::<Vec<_>>()
                    .join("; ");
                let note = t!(
                    strings::EXT_KEPT_DISABLED_NOTE,
                    name = self.extension_name.as_str(),
                    issues = joined.as_str()
                )
                .to_string();
                (false, self.initial_enabled, Some(note))
            } else {
                (self.enabled, self.enabled != self.initial_enabled, None)
            };

        let warnings: Vec<String> = validation_warning
            .into_iter()
            .chain(incomplete_servers_note)
            .collect();
        let apply = ExtensionConfigApply {
            name: self.extension_name,
            scope: self.scope,
            source_kind: self.source_kind,
            enabled: final_enabled,
            write_enabled,
            config_changes,
            secret_changes,
            mcp_server_changes,
            validation_warning: (!warnings.is_empty()).then(|| warnings.join("; ")),
        };
        (apply.has_changes() || apply.validation_warning.is_some()).then_some(apply)
    }
}
