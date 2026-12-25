use lh_core::api::models::WireProtocol;

use crate::{
    composer::Editor,
    config::{
        extension_drawer::ExtensionConfigApply,
        model::{ConfigEdit, ConfigOutcome, ConfigPane, ConfigRoute},
        number_settings::NumberSetting,
        strings,
        surface::ConfigSurface,
    },
    ui::tr,
};

impl ConfigSurface {
    pub fn edit_input(&mut self, text: &str) {
        self.editor_scroll = None;
        let cleaned = text.replace(['\r', '\n'], "");
        if let Some(ConfigEdit::ModelEffort(picker)) = &mut self.edit {
            crate::models::handle_model_effort_paste(picker, &cleaned);
            self.model_list_scroll = None;
        } else if let Some(editor) = self.active_editor_mut() {
            editor.insert(&cleaned);
        }
    }

    pub fn edit_backspace(&mut self) {
        self.editor_scroll = None;
        if let Some(editor) = self.active_editor_mut() {
            editor.backspace();
        }
    }

    pub fn active_editor_mut(&mut self) -> Option<&mut Editor> {
        match self.edit.as_mut()? {
            ConfigEdit::Value { editor, .. } | ConfigEdit::NewModelProtocol { editor } => {
                Some(editor)
            }
            ConfigEdit::ModelEffort(picker) => Some(picker.active_editor_mut()),
            ConfigEdit::ExtensionDrawer(drawer) => drawer.editor.as_mut(),
            ConfigEdit::ConfirmRevoke(_) => None,
        }
    }

    pub fn confirm_edit(&mut self) -> ConfigOutcome {
        match self.edit.take() {
            Some(ConfigEdit::NewModelProtocol { editor }) => {
                self.choose_format_for_model(editor);
                ConfigOutcome::None
            }
            Some(ConfigEdit::Value { key, editor }) => self.confirm_value(key, editor),
            Some(ConfigEdit::ExtensionDrawer(mut drawer)) => {
                drawer.activate_field();
                self.edit = Some(ConfigEdit::ExtensionDrawer(drawer));
                ConfigOutcome::None
            }
            Some(ConfigEdit::ConfirmRevoke(entry)) => ConfigOutcome::Revoke(entry),
            Some(ConfigEdit::ModelEffort(_)) | None => ConfigOutcome::None,
        }
    }

    fn choose_format_for_model(&mut self, editor: Editor) {
        let model_ref = editor.text().trim().to_owned();
        let names_a_model = model_ref
            .split_once('/')
            .is_some_and(|(provider, model)| !provider.is_empty() && !model.is_empty());
        if names_a_model {
            self.open_inline_model_protocol_choice(model_ref, WireProtocol::Auto);
        } else {
            self.show_error(tr(strings::MESSAGE_EXPECTED_MODEL));
            self.edit = Some(ConfigEdit::NewModelProtocol { editor });
        }
    }

    fn confirm_value(&mut self, key: String, editor: Editor) -> ConfigOutcome {
        let scope = self.target_scope;
        let text = editor.text();
        let Some(setting) = NumberSetting::of(&key) else {
            return ConfigOutcome::Write {
                key,
                value: text,
                scope,
            };
        };
        if text.trim().is_empty() {
            return ConfigOutcome::Reset { key, scope };
        }
        match setting.parse(&text) {
            Some(number) => ConfigOutcome::Write {
                key,
                value: number.to_string(),
                scope,
            },
            None => {
                self.show_error(setting.expected());
                self.edit = Some(ConfigEdit::Value { key, editor });
                ConfigOutcome::None
            }
        }
    }

    pub fn cancel(&mut self, is_split: bool) -> ConfigOutcome {
        self.model_list_scroll = None;
        self.editor_scroll = None;
        match self.edit.take() {
            Some(ConfigEdit::ExtensionDrawer(mut drawer)) => {
                if drawer.close_inner_layer() {
                    self.edit = Some(ConfigEdit::ExtensionDrawer(drawer));
                    return ConfigOutcome::None;
                }
                return drawer
                    .finish_on_exit()
                    .map_or(ConfigOutcome::None, ConfigOutcome::ApplyExtensionConfig);
            }
            Some(_) => return ConfigOutcome::None,
            None => {}
        }
        if self.pane == ConfigPane::Rail {
            return ConfigOutcome::Close;
        }
        self.pane = ConfigPane::Rail;
        if !is_split {
            self.route = ConfigRoute::Hub;
            self.reset_scroll_offsets();
            self.rebuild_items(self.rail_index);
        }
        ConfigOutcome::None
    }

    pub fn finish_open_edits(self) -> Option<ExtensionConfigApply> {
        let Some(ConfigEdit::ExtensionDrawer(mut drawer)) = self.edit else {
            return None;
        };
        while drawer.close_inner_layer() {}
        drawer.finish_on_exit()
    }
}
