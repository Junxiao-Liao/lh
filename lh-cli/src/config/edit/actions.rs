use lh_core::api::config::WriteScope;
use lh_core::api::deep_research::DeepResearchToolSelection;

use crate::{
    composer::Editor,
    config::{
        extension_drawer::{ExtensionConfigApply, ExtensionDrawerState},
        model::{ConfigEdit, ConfigItemAction, ConfigOutcome, ConfigPane, ConfigRoute},
        surface::{ConfigSurface, page_index},
    },
};

impl ConfigSurface {
    pub(super) fn execute_action(&mut self, action: ConfigItemAction) -> ConfigOutcome {
        match action {
            ConfigItemAction::SectionHeader
            | ConfigItemAction::InfoOnly
            | ConfigItemAction::SelectOnly => ConfigOutcome::None,
            ConfigItemAction::OpenPage(page) => {
                self.route = ConfigRoute::Page(page);
                self.rail_index = page_index(page);
                self.pane = ConfigPane::Body;
                self.reset_scroll_offsets();
                self.rebuild_items(0);
                ConfigOutcome::None
            }
            ConfigItemAction::ToggleBool { key, current } => ConfigOutcome::Write {
                key,
                value: if current { "false" } else { "true" }.to_owned(),
                scope: self.target_scope,
            },
            ConfigItemAction::PickChoice { key, options, .. } => {
                self.open_inline_choice(key, options);
                ConfigOutcome::None
            }
            ConfigItemAction::PickModelSlot(slot) => ConfigOutcome::OpenModelSlot {
                slot,
                scope: self.target_scope,
            },
            ConfigItemAction::PickModelProtocol { model_ref, current } => {
                self.open_inline_model_protocol_choice(model_ref, current);
                ConfigOutcome::None
            }
            ConfigItemAction::AddModelProtocolOverride => {
                let mut editor = Editor::new();
                let current_primary = self.key_value("model");
                if !current_primary.trim().is_empty() {
                    editor.set_text(current_primary.trim());
                }
                self.edit = Some(ConfigEdit::NewModelProtocol { editor });
                ConfigOutcome::None
            }
            ConfigItemAction::EditText { key, label } => {
                let mut editor = Editor::new();
                editor.set_text(&self.key_value(&key));
                self.edit = Some(ConfigEdit::Value { key, label, editor });
                ConfigOutcome::None
            }
            ConfigItemAction::ToggleToolInList {
                key,
                tool_name,
                enabled,
            } => self.toggle_tool_in_list(key, tool_name, enabled),
            ConfigItemAction::UseAllInstalled { key } => self.use_all_installed_outcome(&key),
            ConfigItemAction::AddExtension => ConfigOutcome::OpenExtensionSetup,
            ConfigItemAction::OpenExtensionConfig(name) => {
                let Some(ext) = self.snapshot.extensions.iter().find(|ext| ext.name == name) else {
                    return ConfigOutcome::None;
                };
                let drawer = ExtensionDrawerState::from_summary(
                    ext,
                    self.target_scope,
                    &self.snapshot.mcp_servers,
                );
                self.editor_scroll = None;
                self.edit = Some(ConfigEdit::ExtensionDrawer(Box::new(drawer)));
                ConfigOutcome::None
            }
            ConfigItemAction::ToggleExtensionEnabled { name, current } => {
                let Some(ext) = self.snapshot.extensions.iter().find(|ext| ext.name == name) else {
                    return ConfigOutcome::None;
                };
                let target_enabled = !current;
                if target_enabled && !ext.validation_issues.is_empty() {
                    let mut drawer = ExtensionDrawerState::from_summary(
                        ext,
                        self.target_scope,
                        &self.snapshot.mcp_servers,
                    );
                    drawer.enabled = true;
                    drawer.refresh_validation_note();
                    self.editor_scroll = None;
                    self.edit = Some(ConfigEdit::ExtensionDrawer(Box::new(drawer)));
                    return ConfigOutcome::None;
                }
                ConfigOutcome::ApplyExtensionConfig(ExtensionConfigApply {
                    name: ext.name.clone(),
                    scope: self.target_scope,
                    source_kind: ext.activation_source(),
                    enabled: target_enabled,
                    write_enabled: true,
                    config_changes: Vec::new(),
                    secret_changes: Vec::new(),
                    mcp_server_changes: Vec::new(),
                    validation_warning: None,
                })
            }
            ConfigItemAction::RevokeGrant(entry) => {
                self.edit = Some(ConfigEdit::ConfirmRevoke(entry));
                ConfigOutcome::None
            }
        }
    }

    pub(in crate::config) fn use_all_installed_outcome(&self, key: &str) -> ConfigOutcome {
        let row = self.snapshot.keys.iter().find(|row| row.name == key);
        let source = row.and_then(|row| row.source);
        let inherited_custom = row
            .and_then(|row| row.shadowed_global.as_deref())
            .and_then(DeepResearchToolSelection::parse)
            .is_some_and(|selection| matches!(selection, DeepResearchToolSelection::Selected(_)));
        if source == Some(self.target_scope) && !inherited_custom {
            ConfigOutcome::Reset {
                key: key.to_owned(),
                scope: self.target_scope,
            }
        } else if self.target_scope == WriteScope::Project
            && (source == Some(WriteScope::Global) || inherited_custom)
        {
            ConfigOutcome::Write {
                key: key.to_owned(),
                value: "*".to_owned(),
                scope: self.target_scope,
            }
        } else {
            ConfigOutcome::None
        }
    }

    fn toggle_tool_in_list(&self, key: String, tool_name: String, enabled: bool) -> ConfigOutcome {
        let available = if key == "deep_research.search_tools" {
            &self.snapshot.search_tools
        } else {
            &self.snapshot.fetch_tools
        };
        let selection = DeepResearchToolSelection::parse(&self.key_value(&key)).unwrap_or_default();
        let mut current = selection.into_names(|| available.clone());
        if enabled {
            current.retain(|item| item != &tool_name);
        } else if !current.iter().any(|item| item == &tool_name) {
            current.push(tool_name);
        }
        let value = if current.is_empty() {
            "none".to_owned()
        } else {
            current.join(",")
        };
        ConfigOutcome::Write {
            key,
            value,
            scope: self.target_scope,
        }
    }
}
