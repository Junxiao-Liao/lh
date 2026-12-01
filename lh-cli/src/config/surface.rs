use lh_core::WriteScope;

use super::{
    extension_view::ConfigSnapshot,
    external_agent_form::{ExternalAgentForm, ExternalAgentSpec},
    grants::GrantEntry,
    pages::{
        ConfigItem, ConfigItemAction, ConfigPageId, ConfigRoute, build_extension_items,
        build_hub_items, build_page_items, parse_csv,
    },
};
use crate::{
    composer::Editor,
    models::{ModelEffortCommit, ModelEffortPicker, ModelSlot, format_effort},
    selection::Selection,
};

#[derive(Clone, Debug)]
pub struct KeyRow {
    pub name: String,
    pub value: String,
    pub source: Option<WriteScope>,
    pub options: Option<Vec<String>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigPane {
    Rail,
    Body,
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
    ModelEffort(Box<ModelEffortPicker>),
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
    ResetSlot {
        slot: ModelSlot,
        scope: WriteScope,
    },
    Revoke(GrantEntry),
    OpenModelSlot {
        slot: ModelSlot,
        scope: WriteScope,
    },
    OpenLogin,
    Close,
}

pub struct ConfigSurface {
    pub route: ConfigRoute,
    pub pane: ConfigPane,
    pub rail_index: usize,
    pub target_scope: WriteScope,
    pub onboarding_entry_page: Option<ConfigPageId>,
    pub snapshot: ConfigSnapshot,
    pub items: Vec<ConfigItem>,
    pub selectable_items: Vec<usize>,
    pub selection: Selection,
    pub body_scroll: Option<usize>,
    pub rail_scroll: Option<usize>,
    pub editor_scroll: Option<usize>,
    pub model_list_scroll: Option<usize>,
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
        let (rail_index, pane) = match &route {
            ConfigRoute::Hub => (0, ConfigPane::Rail),
            ConfigRoute::Page(page) => (page_index(*page), ConfigPane::Body),
            ConfigRoute::Extension(_) => (page_index(ConfigPageId::Extensions), ConfigPane::Body),
        };
        let mut surface = Self {
            route,
            pane,
            rail_index,
            target_scope,
            onboarding_entry_page,
            snapshot,
            items: Vec::new(),
            selectable_items: Vec::new(),
            selection: Selection::new(Vec::new()),
            body_scroll: None,
            rail_scroll: None,
            editor_scroll: None,
            model_list_scroll: None,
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

    pub fn active_rail_page(&self) -> ConfigPageId {
        ConfigPageId::ALL
            .get(self.rail_index)
            .copied()
            .unwrap_or(ConfigPageId::Models)
    }

    pub fn toggle_scope(&mut self) {
        self.target_scope = match self.target_scope {
            WriteScope::Project => WriteScope::Global,
            WriteScope::Global => WriteScope::Project,
        };
        if let Some(ConfigEdit::ModelEffort(picker)) = &mut self.edit {
            picker.scope = self.target_scope;
        }
    }

    pub fn open_model_effort(&mut self, picker: ModelEffortPicker) {
        self.model_list_scroll = None;
        self.editor_scroll = None;
        self.edit = Some(ConfigEdit::ModelEffort(Box::new(picker)));
    }

    pub fn breadcrumb(&self) -> String {
        match &self.route {
            ConfigRoute::Hub => "Config".to_owned(),
            ConfigRoute::Page(page) => match &self.edit {
                Some(ConfigEdit::ModelEffort(picker)) => {
                    format!("Config › {} › {}", page.title(), picker.slot.label())
                }
                _ => format!("Config › {}", page.title()),
            },
            ConfigRoute::Extension(name) => format!("Config › Extensions › {name}"),
        }
    }

    pub fn selected_item_index(&self) -> Option<usize> {
        self.selection
            .selected_index()
            .and_then(|index| self.selectable_items.get(index).copied())
    }

    pub fn selected_item(&self) -> Option<&ConfigItem> {
        self.selected_item_index()
            .and_then(|index| self.items.get(index))
    }

    pub fn move_up(&mut self) {
        match &mut self.edit {
            Some(ConfigEdit::Choice { selection, .. }) => {
                selection.move_up();
                self.editor_scroll = None;
            }
            Some(ConfigEdit::ModelEffort(picker)) => {
                picker.move_up();
                self.editor_scroll = None;
                self.model_list_scroll = None;
            }
            Some(_) => {}
            None if self.pane == ConfigPane::Rail => {
                let count = ConfigPageId::ALL.len();
                self.rail_index = self.rail_index.checked_sub(1).unwrap_or(count - 1);
                self.rail_scroll = None;
                if !matches!(self.route, ConfigRoute::Hub) {
                    self.route = ConfigRoute::Page(self.active_rail_page());
                    self.reset_scroll_offsets();
                    self.rebuild_items(0);
                } else {
                    self.sync_hub_selection_to_rail();
                }
            }
            None => {
                self.selection.move_up();
                self.body_scroll = None;
            }
        }
    }

    pub fn move_down(&mut self) {
        match &mut self.edit {
            Some(ConfigEdit::Choice { selection, .. }) => {
                selection.move_down();
                self.editor_scroll = None;
            }
            Some(ConfigEdit::ModelEffort(picker)) => {
                picker.move_down();
                self.editor_scroll = None;
                self.model_list_scroll = None;
            }
            Some(_) => {}
            None if self.pane == ConfigPane::Rail => {
                self.rail_index = (self.rail_index + 1) % ConfigPageId::ALL.len();
                self.rail_scroll = None;
                if !matches!(self.route, ConfigRoute::Hub) {
                    self.route = ConfigRoute::Page(self.active_rail_page());
                    self.reset_scroll_offsets();
                    self.rebuild_items(0);
                } else {
                    self.sync_hub_selection_to_rail();
                }
            }
            None => {
                self.selection.move_down();
                self.body_scroll = None;
            }
        }
    }

    pub fn move_page_up(&mut self) {
        match &mut self.edit {
            Some(ConfigEdit::Choice { selection, .. }) => {
                selection.move_page_up(8);
                self.editor_scroll = None;
            }
            Some(ConfigEdit::ModelEffort(picker)) => {
                picker.move_page_up();
                self.editor_scroll = None;
                self.model_list_scroll = None;
            }
            Some(_) => {}
            None if self.pane == ConfigPane::Rail => {
                self.rail_index = 0;
                self.rail_scroll = None;
                if !matches!(self.route, ConfigRoute::Hub) {
                    self.route = ConfigRoute::Page(self.active_rail_page());
                    self.reset_scroll_offsets();
                    self.rebuild_items(0);
                } else {
                    self.sync_hub_selection_to_rail();
                }
            }
            None => {
                self.selection.move_page_up(8);
                self.body_scroll = None;
            }
        }
    }

    pub fn move_page_down(&mut self) {
        match &mut self.edit {
            Some(ConfigEdit::Choice { selection, .. }) => {
                selection.move_page_down(8);
                self.editor_scroll = None;
            }
            Some(ConfigEdit::ModelEffort(picker)) => {
                picker.move_page_down();
                self.editor_scroll = None;
                self.model_list_scroll = None;
            }
            Some(_) => {}
            None if self.pane == ConfigPane::Rail => {
                self.rail_index = ConfigPageId::ALL.len().saturating_sub(1);
                self.rail_scroll = None;
                if !matches!(self.route, ConfigRoute::Hub) {
                    self.route = ConfigRoute::Page(self.active_rail_page());
                    self.reset_scroll_offsets();
                    self.rebuild_items(0);
                } else {
                    self.sync_hub_selection_to_rail();
                }
            }
            None => {
                self.selection.move_page_down(8);
                self.body_scroll = None;
            }
        }
    }

    pub fn step_left(&mut self) {
        match &mut self.edit {
            Some(ConfigEdit::ModelEffort(picker)) => picker.step_effort_left(),
            Some(_) => {}
            None => {
                if self.pane == ConfigPane::Body
                    && !matches!(self.route, ConfigRoute::Hub)
                {
                    self.pane = ConfigPane::Rail;
                }
            }
        }
    }

    pub fn step_right(&mut self) {
        match &mut self.edit {
            Some(ConfigEdit::ModelEffort(picker)) => picker.step_effort_right(),
            Some(_) => {}
            None => {
                if self.pane == ConfigPane::Rail {
                    let page = self.active_rail_page();
                    self.route = ConfigRoute::Page(page);
                    self.pane = ConfigPane::Body;
                    self.reset_scroll_offsets();
                    self.rebuild_items(0);
                }
            }
        }
    }

    pub fn select_rail_page(&mut self, index: usize, is_split: bool) {
        self.rail_index = index.min(ConfigPageId::ALL.len().saturating_sub(1));
        let page = self.active_rail_page();
        self.route = ConfigRoute::Page(page);
        self.pane = if is_split {
            ConfigPane::Rail
        } else {
            ConfigPane::Body
        };
        self.reset_scroll_offsets();
        self.rebuild_items(0);
    }

    pub fn normalize_layout(&mut self, is_split: bool) {
        if !is_split && !matches!(self.route, ConfigRoute::Hub) && self.pane == ConfigPane::Rail {
            self.pane = ConfigPane::Body;
        }
    }

    pub fn focus_rail(&mut self) {
        if self.edit.is_none() {
            self.pane = ConfigPane::Rail;
        }
    }

    pub fn focus_body(&mut self) {
        if self.edit.is_none() {
            if self.route == ConfigRoute::Hub {
                self.route = ConfigRoute::Page(self.active_rail_page());
                self.reset_scroll_offsets();
                self.rebuild_items(0);
            }
            self.pane = ConfigPane::Body;
        }
    }

    pub fn sync_filter(&mut self) {
        self.editor_scroll = None;
        match &mut self.edit {
            Some(ConfigEdit::Choice {
                selection,
                filter_editor,
                ..
            }) => {
                selection.set_filter(&filter_editor.text());
            }
            Some(ConfigEdit::ModelEffort(picker)) => {
                if picker.numeric_mode {
                    picker.sync_effort_from_editor();
                } else {
                    picker.sync_filter();
                    self.model_list_scroll = None;
                }
            }
            _ => {}
        }
    }

    pub fn activate_selected(&mut self) -> ConfigOutcome {
        self.message = None;
        self.message_is_error = false;
        if self.pane == ConfigPane::Rail {
            self.focus_body();
            return ConfigOutcome::None;
        }
        let Some(item) = self.selected_item().cloned() else {
            return ConfigOutcome::None;
        };
        self.execute_action(item.action)
    }

    pub fn toggle_selected_space(&mut self) -> ConfigOutcome {
        if self.edit.is_some() || self.pane == ConfigPane::Rail {
            return ConfigOutcome::None;
        }
        let Some(item) = self.selected_item().cloned() else {
            return ConfigOutcome::None;
        };
        let action = item.space_action.unwrap_or(item.action);
        match action {
            ConfigItemAction::ToggleBool { .. }
            | ConfigItemAction::ToggleAcpAgent { .. }
            | ConfigItemAction::ToggleToolInList { .. } => self.execute_action(action),
            _ => ConfigOutcome::None,
        }
    }

    fn execute_action(&mut self, action: ConfigItemAction) -> ConfigOutcome {
        match action {
            ConfigItemAction::SectionHeader | ConfigItemAction::InfoOnly => ConfigOutcome::None,
            ConfigItemAction::OpenPage(page) => {
                self.route = ConfigRoute::Page(page);
                self.rail_index = page_index(page);
                self.pane = ConfigPane::Body;
                self.reset_scroll_offsets();
                self.rebuild_items(0);
                ConfigOutcome::None
            }
            ConfigItemAction::OpenExtension(name) => {
                self.route = ConfigRoute::Extension(name);
                self.pane = ConfigPane::Body;
                self.reset_scroll_offsets();
                self.rebuild_items(0);
                ConfigOutcome::None
            }
            ConfigItemAction::ConnectProvider => ConfigOutcome::OpenLogin,
            ConfigItemAction::ToggleBool { key, current } => ConfigOutcome::Write {
                key,
                value: if current { "false" } else { "true" }.to_owned(),
                scope: self.target_scope,
            },
            ConfigItemAction::ToggleAcpAgent { name, enabled } => ConfigOutcome::Write {
                key: format!("subagents.external.{name}.enabled"),
                value: if enabled { "false" } else { "true" }.to_owned(),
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
            ConfigItemAction::PickModelSlot(slot) => ConfigOutcome::OpenModelSlot {
                slot,
                scope: self.target_scope,
            },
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
        if self.edit.is_some() || self.pane == ConfigPane::Rail {
            return ConfigOutcome::None;
        }
        let Some(item) = self.selected_item().cloned() else {
            return ConfigOutcome::None;
        };
        if let ConfigItemAction::PickModelSlot(slot) = item.action {
            if slot == ModelSlot::Primary {
                return ConfigOutcome::None;
            }
            return ConfigOutcome::ResetSlot {
                slot,
                scope: self.target_scope,
            };
        }
        let Some(key) = item.reset_key else {
            return ConfigOutcome::None;
        };
        ConfigOutcome::Reset {
            key,
            scope: self.target_scope,
        }
    }

    pub fn edit_input(&mut self, text: &str) {
        self.editor_scroll = None;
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
            Some(ConfigEdit::ModelEffort(picker)) => {
                let numeric_input = !cleaned.is_empty()
                    && cleaned.chars().all(|ch| ch.is_ascii_digit() || ch == '.');
                if picker.numeric_mode
                    || (picker.focus == crate::models::ModelEffortFocus::Effort && numeric_input)
                {
                    picker.effort_input(&cleaned);
                } else {
                    picker.filter_input(&cleaned);
                    self.model_list_scroll = None;
                }
            }
            Some(ConfigEdit::ExternalAgent(form)) => {
                form.input(&cleaned);
            }
            _ => {}
        }
    }

    pub fn edit_backspace(&mut self) {
        self.editor_scroll = None;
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
            Some(ConfigEdit::ModelEffort(picker)) => {
                if picker.numeric_mode {
                    picker.effort_backspace();
                } else {
                    picker.filter_backspace();
                    self.model_list_scroll = None;
                }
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
            Some(ConfigEdit::ModelEffort(picker)) => {
                if picker.numeric_mode {
                    Some(&picker.effort_editor)
                } else {
                    Some(&picker.search_editor)
                }
            }
            Some(ConfigEdit::ExternalAgent(form)) => Some(form.active_editor()),
            Some(ConfigEdit::ConfirmRevoke(_)) | Some(ConfigEdit::ConfirmRemoveExternal { .. }) => {
                None
            }
            None => None,
        }
    }

    pub fn active_editor_mut(&mut self) -> Option<&mut Editor> {
        match &mut self.edit {
            Some(ConfigEdit::NewKey { editor }) | Some(ConfigEdit::Value { editor, .. }) => {
                Some(editor)
            }
            Some(ConfigEdit::Choice { filter_editor, .. }) => Some(filter_editor),
            Some(ConfigEdit::ModelEffort(picker)) => {
                if picker.numeric_mode {
                    Some(&mut picker.effort_editor)
                } else {
                    Some(&mut picker.search_editor)
                }
            }
            Some(ConfigEdit::ExternalAgent(form)) => Some(form.active_editor_mut()),
            Some(ConfigEdit::ConfirmRevoke(_)) | Some(ConfigEdit::ConfirmRemoveExternal { .. }) => {
                None
            }
            None => None,
        }
    }

    pub fn confirm_edit(&mut self) -> ConfigOutcome {
        if matches!(self.edit, Some(ConfigEdit::ModelEffort(_))) {
            self.model_list_scroll = None;
        }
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
                ConfigOutcome::Write {
                    key,
                    value,
                    scope: self.target_scope,
                }
            }
            Some(ConfigEdit::ModelEffort(mut picker)) => {
                if picker.advance_to_effort_for_commit() {
                    self.edit = Some(ConfigEdit::ModelEffort(picker));
                    return ConfigOutcome::None;
                }
                match picker.commit() {
                    Some(ModelEffortCommit::Inherit { slot }) => ConfigOutcome::ResetSlot {
                        slot,
                        scope: picker.scope,
                    },
                    Some(ModelEffortCommit::Set {
                        slot,
                        model,
                        effort,
                        ..
                    }) => ConfigOutcome::WriteMany {
                        entries: vec![
                            (slot.model_key().to_owned(), model),
                            (slot.effort_key().to_owned(), format_effort(effort)),
                        ],
                        scope: picker.scope,
                    },
                    None => {
                        self.edit = Some(ConfigEdit::ModelEffort(picker));
                        ConfigOutcome::None
                    }
                }
            }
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
                    format!("subagents.external.{name}.enabled"),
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
        self.cancel_with_split(false)
    }

    pub fn cancel_with_split(&mut self, is_split: bool) -> ConfigOutcome {
        if matches!(self.edit, Some(ConfigEdit::ModelEffort(_))) {
            self.model_list_scroll = None;
        }
        match self.edit.take() {
            Some(ConfigEdit::ExternalAgent(mut form)) => {
                if !form.step_back() {
                    self.edit = Some(ConfigEdit::ExternalAgent(form));
                }
                return ConfigOutcome::None;
            }
            Some(_) => return ConfigOutcome::None,
            None => {}
        }
        match &self.route {
            ConfigRoute::Extension(_) => {
                self.route = ConfigRoute::Page(ConfigPageId::Extensions);
                self.pane = ConfigPane::Body;
                self.reset_scroll_offsets();
                self.rebuild_items(0);
                ConfigOutcome::None
            }
            ConfigRoute::Page(page) => {
                if self.onboarding_entry_page == Some(*page) {
                    return ConfigOutcome::Close;
                }
                if is_split {
                    if self.pane == ConfigPane::Body {
                        self.pane = ConfigPane::Rail;
                        ConfigOutcome::None
                    } else {
                        ConfigOutcome::Close
                    }
                } else {
                    self.route = ConfigRoute::Hub;
                    self.pane = ConfigPane::Rail;
                    self.reset_scroll_offsets();
                    self.rebuild_items(0);
                    ConfigOutcome::None
                }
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
        self.items = match &self.route {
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
        self.selectable_items = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| item.is_selectable().then_some(index))
            .collect();
        let labels: Vec<String> = self
            .selectable_items
            .iter()
            .filter_map(|index| self.items.get(*index))
            .map(|item| format!("{} {}", item.display_row(), item.description))
            .collect();
        let mut selection = Selection::new(labels);
        selection.select_position(preserve_pos);
        self.selection = selection;
    }

    fn reset_scroll_offsets(&mut self) {
        self.body_scroll = None;
        self.rail_scroll = None;
        self.editor_scroll = None;
        self.model_list_scroll = None;
    }

    pub fn set_body_scroll(&mut self, offset: usize) {
        self.body_scroll = Some(offset);
    }

    pub fn set_rail_scroll(&mut self, offset: usize) {
        self.rail_scroll = Some(offset);
    }

    pub fn set_editor_scroll(&mut self, offset: usize) {
        self.editor_scroll = Some(offset);
    }

    pub fn set_model_list_scroll(&mut self, offset: usize) {
        self.model_list_scroll = Some(offset);
    }

    fn sync_hub_selection_to_rail(&mut self) {
        if self.route != ConfigRoute::Hub {
            return;
        }
        let target_page = self.active_rail_page();
        if let Some(pos) = self
            .selection
            .visible()
            .iter()
            .position(|(idx, _)| {
                self.selectable_items
                    .get(*idx)
                    .and_then(|item_index| self.items.get(*item_index))
                    .is_some_and(|item| matches!(item.action, ConfigItemAction::OpenPage(p) if p == target_page))
            })
        {
            self.selection.select_position(pos);
        }
    }
}

fn page_index(page: ConfigPageId) -> usize {
    ConfigPageId::ALL
        .iter()
        .position(|candidate| *candidate == page)
        .unwrap_or(0)
}

fn external_agent_entries(spec: ExternalAgentSpec) -> Vec<(String, String)> {
    let mut entries = vec![
        (
            format!("subagents.external.{}.enabled", spec.name),
            "true".to_owned(),
        ),
        (
            format!("subagents.external.{}.command", spec.name),
            spec.command,
        ),
    ];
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
