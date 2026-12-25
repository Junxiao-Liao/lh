use crate::{
    composer::Editor,
    config::{
        extension_drawer::{ExtensionConfigApply, ExtensionDrawerState},
        model::{ConfigEdit, ConfigItemAction, ConfigOutcome},
        number_settings::NumberSetting,
        surface::ConfigSurface,
    },
};

impl ConfigSurface {
    pub(super) fn execute_action(&mut self, action: ConfigItemAction) -> ConfigOutcome {
        match action {
            ConfigItemAction::SectionHeader
            | ConfigItemAction::InfoOnly
            | ConfigItemAction::SelectOnly => ConfigOutcome::None,
            ConfigItemAction::PickChoice { key, options } => {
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
                editor.set_text(self.key_value("model").trim());
                editor.select_whole_text();
                self.edit = Some(ConfigEdit::NewModelProtocol { editor });
                ConfigOutcome::None
            }
            ConfigItemAction::EditText { key } => {
                let mut editor = Editor::new();
                let stored = self.key_value(&key);
                match NumberSetting::of(&key) {
                    Some(setting) => {
                        editor.set_text(&setting.editable(&stored));
                        editor.select_whole_text();
                    }
                    None => editor.set_text(&stored),
                }
                self.edit = Some(ConfigEdit::Value { key, editor });
                ConfigOutcome::None
            }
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
}
