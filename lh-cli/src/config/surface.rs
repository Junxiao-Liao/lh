use lh_core::WriteScope;

use super::{
    extension_view::ConfigSnapshot,
    external_agent_form::{ExternalAgentForm, ExternalAgentSpec},
    grants::GrantEntry,
    pages::{
        ConfigItem, ConfigItemAction, ConfigPageId, ConfigRoute, build_extension_items,
        build_global_search_items, build_hub_items, build_page_items, parse_csv,
    },
};
use crate::{composer::Editor, models::EffortSlider, selection::Selection};

#[derive(Clone, Debug)]
pub struct KeyRow {
    pub name: String,
    pub value: String,
    pub source: Option<WriteScope>,
    pub options: Option<Vec<String>>,
}

#[derive(Clone, Debug)]
pub enum ConfigEdit {
    NewKey {
        editor: Editor,
    },
    Value {
        key: String,
        label: String,
        editor: Editor,
    },
    Choice {
        key: String,
        label: String,
        selection: Selection,
        filter_editor: Editor,
    },
    Effort {
        key: String,
        label: String,
        slider: EffortSlider,
    },
    ExternalAgent(Box<ExternalAgentForm>),
    ConfirmRevoke(GrantEntry),
    ConfirmRemoveExternal {
        name: String,
    },
}

#[derive(Clone, Debug)]
pub enum ConfigOutcome {
    None,
    Write {
        key: String,
        value: String,
        scope: WriteScope,
    },
    WriteAndOpenModelPicker {
        key: String,
        value: String,
        scope: WriteScope,
        model_key: String,
        model_label: String,
    },
    WriteMany {
        entries: Vec<(String, String)>,
        scope: WriteScope,
    },
    Reset {
        key: String,
        scope: WriteScope,
    },
    ResetMany {
        keys: Vec<String>,
        scope: WriteScope,
    },
    Revoke(GrantEntry),
    OpenModelPicker {
        key: String,
        label: String,
        scope: WriteScope,
    },
    OpenLogin,
    Close,
}

pub struct ConfigSurface {
    pub route: ConfigRoute,
    pub target_scope: WriteScope,
    pub onboarding_entry_page: Option<ConfigPageId>,
    pub snapshot: ConfigSnapshot,
    pub items: Vec<ConfigItem>,
    pub selection: Selection,
    pub filter_editor: Editor,
    pub edit: Option<ConfigEdit>,
    pub message: Option<String>,
    pub message_is_error: bool,
}

impl ConfigSurface {
    pub fn new(snapshot: ConfigSnapshot, target_scope: WriteScope) -> Self {
        Self::at_route(snapshot, target_scope, ConfigRoute::Hub, None)
    }

    pub fn at_route(
        snapshot: ConfigSnapshot,
        target_scope: WriteScope,
        route: ConfigRoute,
        onboarding_entry_page: Option<ConfigPageId>,
    ) -> Self {
        let mut surface = Self {
            route,
            target_scope,
            onboarding_entry_page,
            snapshot,
            items: Vec::new(),
            selection: Selection::new(Vec::new()),
            filter_editor: Editor::new(),
            edit: None,
            message: None,
            message_is_error: false,
        };
        surface.rebuild_items(0);
        surface
    }

    pub fn refresh(&mut self, snapshot: ConfigSnapshot) {
        let pos = self.selection.selected_position();
        self.snapshot = snapshot;
        self.rebuild_items(pos);
    }

    pub fn toggle_scope(&mut self) {
        self.target_scope = match self.target_scope {
            WriteScope::Project => WriteScope::Global,
            WriteScope::Global => WriteScope::Project,
        };
    }

    pub fn breadcrumb(&self) -> String {
        match &self.route {
            ConfigRoute::Hub => "Config".to_owned(),
            ConfigRoute::Page(page) => format!("Config › {}", page.title()),
            ConfigRoute::Extension(name) => format!("Config › Extensions › {name}"),
        }
    }

    pub fn selected_item(&self) -> Option<&ConfigItem> {
        self.selection
            .selected_index()
            .and_then(|idx| self.items.get(idx))
    }

    fn selected_is_header(&self) -> bool {
        self.selected_item()
            .is_some_and(ConfigItem::is_section_header)
    }

    fn skip_headers_forward(&mut self) {
        let len = self.selection.len();
        for _ in 0..len {
            if !self.selected_is_header() {
                return;
            }
            self.selection.move_down();
        }
    }

    fn skip_headers_backward(&mut self) {
        let len = self.selection.len();
        for _ in 0..len {
            if !self.selected_is_header() {
                return;
            }
            self.selection.move_up();
        }
    }

    pub fn move_up(&mut self) {
        match &mut self.edit {
            Some(ConfigEdit::Choice { selection, .. }) => selection.move_up(),
            Some(_) => {}
            None => {
                self.selection.move_up();
                self.skip_headers_backward();
            }
        }
    }

    pub fn move_down(&mut self) {
        match &mut self.edit {
            Some(ConfigEdit::Choice { selection, .. }) => selection.move_down(),
            Some(_) => {}
            None => {
                self.selection.move_down();
                self.skip_headers_forward();
            }
        }
    }

    pub fn move_page_up(&mut self) {
        match &mut self.edit {
            Some(ConfigEdit::Choice { selection, .. }) => selection.move_page_up(8),
            Some(_) => {}
            None => {
                self.selection.move_page_up(8);
                if self.selection.selected_position() == 0 {
                    self.skip_headers_forward();
                } else {
                    self.skip_headers_backward();
                }
            }
        }
    }

    pub fn move_page_down(&mut self) {
        match &mut self.edit {
            Some(ConfigEdit::Choice { selection, .. }) => selection.move_page_down(8),
            Some(_) => {}
            None => {
                self.selection.move_page_down(8);
                let last = self.selection.len().saturating_sub(1);
                if self.selection.selected_position() >= last {
                    self.skip_headers_backward();
                } else {
                    self.skip_headers_forward();
                }
            }
        }
    }

    pub fn filter_input(&mut self, text: &str) {
        let cleaned = text.replace(['\r', '\n'], "");
        let was_empty = self.filter_editor.text().trim().is_empty();
        self.filter_editor.insert(&cleaned);
        let is_empty = self.filter_editor.text().trim().is_empty();
        if was_empty != is_empty {
            self.rebuild_items(0);
        } else {
            self.selection.set_filter(&self.filter_editor.text());
            self.skip_headers_forward();
        }
    }

    pub fn filter_backspace(&mut self) {
        let was_empty = self.filter_editor.text().trim().is_empty();
        self.filter_editor.backspace();
        let is_empty = self.filter_editor.text().trim().is_empty();
        if was_empty != is_empty {
            self.rebuild_items(0);
        } else {
            self.selection.set_filter(&self.filter_editor.text());
            self.skip_headers_forward();
        }
    }

    pub fn clear_filter(&mut self) {
        let was_empty = self.filter_editor.text().trim().is_empty();
        self.filter_editor.clear();
        if !was_empty {
            self.rebuild_items(0);
        } else {
            self.selection.set_filter("");
            self.skip_headers_forward();
        }
    }

    pub fn sync_filter(&mut self) {
        match &mut self.edit {
            Some(ConfigEdit::Choice {
                selection,
                filter_editor,
                ..
            }) => {
                selection.set_filter(&filter_editor.text());
            }
            Some(ConfigEdit::Effort { slider, .. }) => slider.sync_from_editor(),
            None => {
                self.rebuild_items(0);
            }
            _ => {}
        }
    }

    pub fn activate_selected(&mut self) -> ConfigOutcome {
        self.message = None;
        self.message_is_error = false;
        let Some(item) = self.selected_item().cloned() else {
            return ConfigOutcome::None;
        };
        match item.action {
            ConfigItemAction::SectionHeader | ConfigItemAction::InfoOnly => ConfigOutcome::None,
            ConfigItemAction::OpenPage(page) => {
                self.route = ConfigRoute::Page(page);
                self.filter_editor.clear();
                self.rebuild_items(0);
                ConfigOutcome::None
            }
            ConfigItemAction::OpenExtension(name) => {
                self.route = ConfigRoute::Extension(name);
                self.filter_editor.clear();
                self.rebuild_items(0);
                ConfigOutcome::None
            }
            ConfigItemAction::ConnectProvider => ConfigOutcome::OpenLogin,
            ConfigItemAction::ToggleBool { key, current } => ConfigOutcome::Write {
                key,
                value: if current { "false" } else { "true" }.to_owned(),
                scope: self.target_scope,
            },
            ConfigItemAction::PickChoice {
                key,
                label,
                options,
            } => {
                let current_val = self.key_value(&key);
                let mut selection = Selection::new(options.clone());
                if let Some(pos) = options.iter().position(|opt| opt == &current_val) {
                    selection.select_position(pos);
                }
                self.edit = Some(ConfigEdit::Choice {
                    key,
                    label,
                    selection,
                    filter_editor: Editor::new(),
                });
                ConfigOutcome::None
            }
            ConfigItemAction::PickModel { key, label } => ConfigOutcome::OpenModelPicker {
                key,
                label,
                scope: self.target_scope,
            },
            ConfigItemAction::EditEffort {
                key,
                label,
                model_key,
            } => {
                let current = self.key_value(&key).parse::<f64>().unwrap_or(0.0);
                let model_ref = self.key_value(model_key);
                let model_name = (!model_ref.is_empty()).then_some(model_ref.clone());
                let levels = self
                    .snapshot
                    .model_levels
                    .get(&model_ref)
                    .cloned()
                    .unwrap_or_else(|| {
                        if model_ref.is_empty() {
                            Vec::new()
                        } else {
                            lh_core::infer_thinking(&model_ref, None).0
                        }
                    });
                self.edit = Some(ConfigEdit::Effort {
                    key,
                    label,
                    slider: EffortSlider::new(current, model_name, levels),
                });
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
            } => {
                let available = if key == "research.search_tools" {
                    &self.snapshot.search_tools
                } else {
                    &self.snapshot.fetch_tools
                };
                let mut current = parse_csv(&self.key_value(&key));
                if current.is_empty() {
                    current = available.clone();
                }
                if enabled {
                    current.retain(|item| item != &tool_name);
                } else if !current.iter().any(|item| item == &tool_name) {
                    current.push(tool_name);
                }
                let value = current.join(",");
                ConfigOutcome::Write {
                    key,
                    value,
                    scope: self.target_scope,
                }
            }
            ConfigItemAction::AddExternalAgent => {
                self.edit = Some(ConfigEdit::ExternalAgent(Box::default()));
                ConfigOutcome::None
            }
            ConfigItemAction::RemoveExternalAgent { name } => {
                self.edit = Some(ConfigEdit::ConfirmRemoveExternal { name });
                ConfigOutcome::None
            }
            ConfigItemAction::RevokeGrant(entry) => {
                self.edit = Some(ConfigEdit::ConfirmRevoke(entry));
                ConfigOutcome::None
            }
            ConfigItemAction::AddCustomKey => {
                self.edit = Some(ConfigEdit::NewKey {
                    editor: Editor::new(),
                });
                ConfigOutcome::None
            }
        }
    }

    pub fn reset_selected(&mut self) -> ConfigOutcome {
        if self.edit.is_some() {
            return ConfigOutcome::None;
        }
        let Some(key) = self
            .selected_item()
            .and_then(|item| item.reset_key.clone())
        else {
            return ConfigOutcome::None;
        };
        ConfigOutcome::Reset {
            key,
            scope: self.target_scope,
        }
    }

    pub fn edit_input(&mut self, text: &str) {
        let cleaned = text.replace(['\r', '\n'], "");
        match &mut self.edit {
            Some(ConfigEdit::NewKey { editor }) | Some(ConfigEdit::Value { editor, .. }) => {
                editor.insert(&cleaned);
            }
            Some(ConfigEdit::Choice {
                selection,
                filter_editor,
                ..
            }) => {
                filter_editor.insert(&cleaned);
                selection.set_filter(&filter_editor.text());
            }
            Some(ConfigEdit::Effort { slider, .. }) => {
                slider.input_text(&cleaned);
            }
            Some(ConfigEdit::ExternalAgent(form)) => {
                form.input(&cleaned);
            }
            _ => {}
        }
    }

    pub fn edit_backspace(&mut self) {
        match &mut self.edit {
            Some(ConfigEdit::NewKey { editor }) | Some(ConfigEdit::Value { editor, .. }) => {
                editor.backspace();
            }
            Some(ConfigEdit::Choice {
                selection,
                filter_editor,
                ..
            }) => {
                filter_editor.backspace();
                selection.set_filter(&filter_editor.text());
            }
            Some(ConfigEdit::Effort { slider, .. }) => {
                slider.backspace();
            }
            Some(ConfigEdit::ExternalAgent(form)) => {
                form.backspace();
            }
            _ => {}
        }
    }

    pub fn active_editor(&self) -> Option<&Editor> {
        match &self.edit {
            Some(ConfigEdit::NewKey { editor }) | Some(ConfigEdit::Value { editor, .. }) => {
                Some(editor)
            }
            Some(ConfigEdit::Choice { filter_editor, .. }) => Some(filter_editor),
            Some(ConfigEdit::Effort { slider, .. }) => Some(&slider.editor),
            Some(ConfigEdit::ExternalAgent(form)) => Some(form.active_editor()),
            Some(ConfigEdit::ConfirmRevoke(_)) | Some(ConfigEdit::ConfirmRemoveExternal { .. }) => {
                None
            }
            None => Some(&self.filter_editor),
        }
    }

    pub fn active_editor_mut(&mut self) -> Option<&mut Editor> {
        match &mut self.edit {
            Some(ConfigEdit::NewKey { editor }) | Some(ConfigEdit::Value { editor, .. }) => {
                Some(editor)
            }
            Some(ConfigEdit::Choice { filter_editor, .. }) => Some(filter_editor),
            Some(ConfigEdit::Effort { slider, .. }) => Some(&mut slider.editor),
            Some(ConfigEdit::ExternalAgent(form)) => Some(form.active_editor_mut()),
            Some(ConfigEdit::ConfirmRevoke(_)) | Some(ConfigEdit::ConfirmRemoveExternal { .. }) => {
                None
            }
            None => Some(&mut self.filter_editor),
        }
    }

    pub fn active_slider_mut(&mut self) -> Option<&mut EffortSlider> {
        match &mut self.edit {
            Some(ConfigEdit::Effort { slider, .. }) => Some(slider),
            _ => None,
        }
    }

    pub fn confirm_edit(&mut self) -> ConfigOutcome {
        match self.edit.take() {
            Some(ConfigEdit::NewKey { editor }) => {
                let key = editor.text().trim().to_owned();
                if key.is_empty() {
                    return ConfigOutcome::None;
                }
                let label = key.clone();
                self.edit = Some(ConfigEdit::Value {
                    key,
                    label,
                    editor: Editor::new(),
                });
                ConfigOutcome::None
            }
            Some(ConfigEdit::Value { key, editor, .. }) => ConfigOutcome::Write {
                key,
                value: editor.text(),
                scope: self.target_scope,
            },
            Some(ConfigEdit::Choice {
                key,
                label,
                selection,
                filter_editor,
            }) => {
                let Some(value) = selection.selected_item().map(str::to_owned) else {
                    self.edit = Some(ConfigEdit::Choice {
                        key,
                        label,
                        selection,
                        filter_editor,
                    });
                    return ConfigOutcome::None;
                };
                if key == "edit.mode" && value == "lazy" {
                    ConfigOutcome::WriteAndOpenModelPicker {
                        key,
                        value,
                        scope: self.target_scope,
                        model_key: "edit.apply_model".to_owned(),
                        model_label: "Fast edit apply model".to_owned(),
                    }
                } else {
                    ConfigOutcome::Write {
                        key,
                        value,
                        scope: self.target_scope,
                    }
                }
            }
            Some(ConfigEdit::Effort { key, slider, .. }) => ConfigOutcome::Write {
                key,
                value: slider.value_string(),
                scope: self.target_scope,
            },
            Some(ConfigEdit::ExternalAgent(mut form)) => match form.advance() {
                Some(spec) => ConfigOutcome::WriteMany {
                    entries: external_agent_entries(spec),
                    scope: self.target_scope,
                },
                None => {
                    self.edit = Some(ConfigEdit::ExternalAgent(form));
                    ConfigOutcome::None
                }
            },
            Some(ConfigEdit::ConfirmRevoke(entry)) => ConfigOutcome::Revoke(entry),
            Some(ConfigEdit::ConfirmRemoveExternal { name }) => ConfigOutcome::ResetMany {
                keys: vec![
                    format!("subagents.external.{name}.command"),
                    format!("subagents.external.{name}.args"),
                    format!("subagents.external.{name}.env"),
                    format!("subagents.external.{name}.description"),
                ],
                scope: self.target_scope,
            },
            None => ConfigOutcome::None,
        }
    }

    pub fn cancel(&mut self) -> ConfigOutcome {
        if let Some(ConfigEdit::ExternalAgent(mut form)) = self.edit.take() {
            if !form.step_back() {
                self.edit = Some(ConfigEdit::ExternalAgent(form));
            }
            return ConfigOutcome::None;
        }
        if self.edit.take().is_some() {
            return ConfigOutcome::None;
        }
        if !self.filter_editor.is_empty() {
            self.clear_filter();
            return ConfigOutcome::None;
        }
        match &self.route {
            ConfigRoute::Extension(_) => {
                self.route = ConfigRoute::Page(ConfigPageId::Extensions);
                self.rebuild_items(0);
                ConfigOutcome::None
            }
            ConfigRoute::Page(page) => {
                if self.onboarding_entry_page == Some(*page) {
                    return ConfigOutcome::Close;
                }
                self.route = ConfigRoute::Hub;
                self.rebuild_items(0);
                ConfigOutcome::None
            }
            ConfigRoute::Hub => ConfigOutcome::Close,
        }
    }

    fn key_value(&self, key: &str) -> String {
        self.snapshot
            .keys
            .iter()
            .find(|row| row.name == key)
            .map(|row| row.value.clone())
            .unwrap_or_default()
    }

    fn rebuild_items(&mut self, preserve_pos: usize) {
        let query = self.filter_editor.text();
        let has_query = !query.trim().is_empty();
        let mut items = match &self.route {
            ConfigRoute::Hub if has_query => build_global_search_items(&self.snapshot),
            ConfigRoute::Hub => build_hub_items(&self.snapshot),
            ConfigRoute::Page(page) => build_page_items(*page, &self.snapshot),
            ConfigRoute::Extension(name) => match self
                .snapshot
                .extensions
                .iter()
                .find(|ext| ext.name == *name)
            {
                Some(ext) => build_extension_items(ext, &self.snapshot),
                None => Vec::new(),
            },
        };
        if has_query {
            items.retain(|item| !item.is_section_header());
        }
        self.items = items;
        let labels: Vec<String> = self
            .items
            .iter()
            .map(|item| format!("{} {}", item.display_row(), item.search_blob))
            .collect();
        let mut selection = Selection::new(labels);
        if has_query {
            selection.set_filter(&query);
        }
        selection.select_position(preserve_pos);
        self.selection = selection;
        self.skip_headers_forward();
    }
}

fn external_agent_entries(spec: ExternalAgentSpec) -> Vec<(String, String)> {
    let mut entries = vec![(
        format!("subagents.external.{}.command", spec.name),
        spec.command,
    )];
    if let Some(args) = spec.args {
        entries.push((format!("subagents.external.{}.args", spec.name), args));
    }
    if let Some(env) = spec.env {
        entries.push((format!("subagents.external.{}.env", spec.name), env));
    }
    if let Some(description) = spec.description {
        entries.push((
            format!("subagents.external.{}.description", spec.name),
            description,
        ));
    }
    entries
}
