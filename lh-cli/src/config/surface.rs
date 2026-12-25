use lh_core::api::config::WriteScope;

use super::{
    extension_view::ConfigSnapshot,
    model::{ConfigEdit, ConfigItem, ConfigItemAction, ConfigPageId, ConfigPane, ConfigRoute},
    pages_core::{build_hub_items, build_page_items},
};
use crate::{models::ModelEffortPicker, selection::Selection};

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
    pub inline_choice: Option<super::model::InlineChoice>,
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
            inline_choice: None,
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
        self.set_scope(match self.target_scope {
            WriteScope::Project => WriteScope::Global,
            WriteScope::Global => WriteScope::Project,
        });
    }

    pub fn set_scope(&mut self, scope: WriteScope) {
        if self.target_scope == scope {
            return;
        }
        self.target_scope = scope;
        match &mut self.edit {
            Some(ConfigEdit::ModelEffort(picker)) => picker.scope = scope,
            Some(ConfigEdit::ExtensionDrawer(drawer)) => drawer.set_scope(scope),
            _ => {}
        }
    }

    pub fn open_model_effort(&mut self, picker: ModelEffortPicker) {
        self.model_list_scroll = None;
        self.editor_scroll = None;
        self.edit = Some(ConfigEdit::ModelEffort(Box::new(picker)));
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
            Some(ConfigEdit::ModelProtocolChoice { selection, .. }) => {
                selection.move_up();
                self.editor_scroll = None;
            }
            Some(ConfigEdit::ModelEffort(picker)) => {
                picker.move_up();
                self.editor_scroll = None;
                self.model_list_scroll = None;
            }
            Some(ConfigEdit::ExtensionDrawer(drawer)) => {
                drawer.move_up();
                self.editor_scroll = None;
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
                    self.body_scroll = None;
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
            Some(ConfigEdit::ModelProtocolChoice { selection, .. }) => {
                selection.move_down();
                self.editor_scroll = None;
            }
            Some(ConfigEdit::ModelEffort(picker)) => {
                picker.move_down();
                self.editor_scroll = None;
                self.model_list_scroll = None;
            }
            Some(ConfigEdit::ExtensionDrawer(drawer)) => {
                drawer.move_down();
                self.editor_scroll = None;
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
                    self.body_scroll = None;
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
            Some(ConfigEdit::ModelProtocolChoice { selection, .. }) => {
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
                    self.body_scroll = None;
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
            Some(ConfigEdit::ModelProtocolChoice { selection, .. }) => {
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
                    self.body_scroll = None;
                    self.sync_hub_selection_to_rail();
                }
            }
            None => {
                self.selection.move_page_down(8);
                self.body_scroll = None;
            }
        }
    }

    pub fn move_home(&mut self) {
        if let Some(ConfigEdit::ExtensionDrawer(drawer)) = &mut self.edit {
            drawer.move_home();
            self.editor_scroll = None;
            return;
        }
        if self.edit.is_some() {
            return;
        }
        if self.pane == ConfigPane::Rail {
            self.rail_index = 0;
            self.rail_scroll = None;
            if !matches!(self.route, ConfigRoute::Hub) {
                self.route = ConfigRoute::Page(self.active_rail_page());
                self.reset_scroll_offsets();
                self.rebuild_items(0);
            } else {
                self.body_scroll = None;
                self.sync_hub_selection_to_rail();
            }
        } else {
            self.selection.select_position(0);
            self.body_scroll = None;
        }
    }

    pub fn move_end(&mut self) {
        if let Some(ConfigEdit::ExtensionDrawer(drawer)) = &mut self.edit {
            drawer.move_end();
            self.editor_scroll = None;
            return;
        }
        if self.edit.is_some() {
            return;
        }
        if self.pane == ConfigPane::Rail {
            self.rail_index = ConfigPageId::ALL.len().saturating_sub(1);
            self.rail_scroll = None;
            if !matches!(self.route, ConfigRoute::Hub) {
                self.route = ConfigRoute::Page(self.active_rail_page());
                self.reset_scroll_offsets();
                self.rebuild_items(0);
            } else {
                self.body_scroll = None;
                self.sync_hub_selection_to_rail();
            }
        } else {
            let last = self.selection.len().saturating_sub(1);
            self.selection.select_position(last);
            self.body_scroll = None;
        }
    }

    pub fn step_left(&mut self) -> super::model::ConfigOutcome {
        match &mut self.edit {
            Some(ConfigEdit::ModelEffort(picker)) => {
                picker.step_effort_left();
                super::model::ConfigOutcome::None
            }
            Some(ConfigEdit::ExtensionDrawer(drawer)) => {
                drawer.step_value(false);
                super::model::ConfigOutcome::None
            }
            Some(_) => super::model::ConfigOutcome::None,
            None => {
                if self.inline_choice.is_some() {
                    return super::model::ConfigOutcome::None;
                }
                if self.pane == ConfigPane::Body && !matches!(self.route, ConfigRoute::Hub) {
                    if let Some(outcome) = self.step_choice_value(false) {
                        return outcome;
                    }
                    self.pane = ConfigPane::Rail;
                }
                super::model::ConfigOutcome::None
            }
        }
    }

    pub fn step_right(&mut self) -> super::model::ConfigOutcome {
        match &mut self.edit {
            Some(ConfigEdit::ModelEffort(picker)) => {
                picker.step_effort_right();
                super::model::ConfigOutcome::None
            }
            Some(ConfigEdit::ExtensionDrawer(drawer)) => {
                drawer.step_value(true);
                super::model::ConfigOutcome::None
            }
            Some(_) => super::model::ConfigOutcome::None,
            None => {
                if self.inline_choice.is_some() {
                    return super::model::ConfigOutcome::None;
                }
                if self.pane == ConfigPane::Body
                    && !matches!(self.route, ConfigRoute::Hub)
                    && let Some(outcome) = self.step_choice_value(true)
                {
                    return outcome;
                }
                if self.pane == ConfigPane::Rail {
                    let page = self.active_rail_page();
                    self.route = ConfigRoute::Page(page);
                    self.pane = ConfigPane::Body;
                    self.reset_scroll_offsets();
                    self.rebuild_items(0);
                }
                super::model::ConfigOutcome::None
            }
        }
    }

    pub fn select_rail_page(&mut self, index: usize, is_split: bool) {
        self.rail_index = index.min(ConfigPageId::ALL.len().saturating_sub(1));
        let page = self.active_rail_page();
        self.route = ConfigRoute::Page(page);
        let _ = is_split;
        self.pane = ConfigPane::Body;
        self.reset_scroll_offsets();
        self.rebuild_items(0);
    }

    pub fn cycle_page(&mut self, forward: bool, is_split: bool) {
        if self.edit.is_some() {
            return;
        }
        let count = ConfigPageId::ALL.len();
        self.rail_index = if forward {
            (self.rail_index + 1) % count
        } else {
            self.rail_index.checked_sub(1).unwrap_or(count - 1)
        };
        self.route = ConfigRoute::Page(self.active_rail_page());
        if !is_split {
            self.pane = ConfigPane::Body;
        }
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

    pub(super) fn key_value(&self, key: &str) -> String {
        self.snapshot
            .keys
            .iter()
            .find(|row| row.name == key)
            .map_or_default(|row| row.value.clone())
    }

    pub(super) fn rebuild_items(&mut self, preserve_pos: usize) {
        self.items = match &self.route {
            ConfigRoute::Hub => build_hub_items(&self.snapshot),
            ConfigRoute::Page(page) => build_page_items(*page, &self.snapshot),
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

    pub(super) fn reset_scroll_offsets(&mut self) {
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

    pub(super) fn sync_hub_selection_to_rail(&mut self) {
        if self.route != ConfigRoute::Hub {
            return;
        }
        let target_page = self.active_rail_page();
        if let Some(pos) = self.selection.visible().iter().position(|(idx, _)| {
            self.selectable_items
                .get(*idx)
                .and_then(|item_index| self.items.get(*item_index))
                .is_some_and(
                    |item| matches!(item.action, ConfigItemAction::OpenPage(p) if p == target_page),
                )
        }) {
            self.selection.select_position(pos);
        }
    }
}

pub(super) fn page_index(page: ConfigPageId) -> usize {
    ConfigPageId::ALL
        .iter()
        .position(|candidate| *candidate == page)
        .unwrap_or(0)
}
