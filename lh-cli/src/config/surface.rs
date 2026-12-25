use lh_core::api::config::WriteScope;

use super::{
    extension_view::ConfigSnapshot,
    model::{
        ConfigEdit, ConfigItem, ConfigOutcome, ConfigPageId, ConfigPane, ConfigRoute, InlineChoice,
    },
    pages_core::{build_hub_items, build_page_items},
};
use crate::{models::ModelEffortPicker, selection::Selection, ui::RowMove};

const TWO_PANES_WIDTH: u16 = 100;

pub fn has_two_panes(width: u16) -> bool {
    width >= TWO_PANES_WIDTH
}

pub struct ConfigSurface {
    pub route: ConfigRoute,
    pub pane: ConfigPane,
    pub rail_index: usize,
    pub target_scope: WriteScope,
    pub snapshot: ConfigSnapshot,
    pub items: Vec<ConfigItem>,
    pub selectable_items: Vec<usize>,
    pub selection: Selection,
    pub body_scroll: Option<usize>,
    pub rail_scroll: Option<usize>,
    pub editor_scroll: Option<usize>,
    pub model_list_scroll: Option<usize>,
    pub edit: Option<ConfigEdit>,
    pub inline_choice: Option<InlineChoice>,
    pub message: Option<String>,
    pub message_is_error: bool,
}

impl ConfigSurface {
    pub fn new(snapshot: ConfigSnapshot, target_scope: WriteScope) -> Self {
        Self::at_route(snapshot, target_scope, ConfigRoute::Hub)
    }

    pub fn at_route(
        snapshot: ConfigSnapshot,
        target_scope: WriteScope,
        route: ConfigRoute,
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

    pub fn move_rows(&mut self, movement: RowMove) {
        self.editor_scroll = None;
        self.message = None;
        match &mut self.edit {
            Some(ConfigEdit::ModelEffort(_)) => self.model_list_scroll = None,
            Some(ConfigEdit::ExtensionDrawer(drawer)) => drawer.move_rows(movement),
            Some(_) => {}
            None if self.pane == ConfigPane::Rail => {
                self.show_rail_page(movement.applied(self.rail_index, ConfigPageId::ALL.len()));
            }
            None => {
                let row =
                    movement.applied(self.selection.selected_position(), self.selection.len());
                self.selection.select_position(row);
                self.body_scroll = None;
            }
        }
    }

    fn show_rail_page(&mut self, index: usize) {
        self.rail_index = index;
        self.rail_scroll = None;
        self.body_scroll = None;
        if self.route == ConfigRoute::Hub {
            self.selection.select_position(index);
        } else {
            self.open_page(self.active_rail_page());
        }
    }

    pub(super) fn open_page(&mut self, page: ConfigPageId) {
        self.rail_index = page_index(page);
        self.route = ConfigRoute::Page(page);
        self.reset_scroll_offsets();
        self.rebuild_items(0);
    }

    pub fn step_value(&mut self, forward: bool, is_split: bool) -> ConfigOutcome {
        if let Some(ConfigEdit::ExtensionDrawer(drawer)) = &mut self.edit {
            drawer.step_value(forward);
            return ConfigOutcome::None;
        }
        if self.edit.is_some() || self.inline_choice.is_some() {
            return ConfigOutcome::None;
        }
        match self.pane {
            ConfigPane::Rail if forward => self.focus_body(),
            ConfigPane::Rail => {}
            ConfigPane::Body if self.route == ConfigRoute::Hub => {}
            ConfigPane::Body => match self.step_choice_value(forward) {
                Some(outcome) => return outcome,
                None if !forward => self.leave_page(is_split),
                None => {}
            },
        }
        ConfigOutcome::None
    }

    pub fn select_rail_page(&mut self, index: usize) {
        self.rail_index = index.min(ConfigPageId::ALL.len().saturating_sub(1));
        self.open_page(self.active_rail_page());
        self.pane = ConfigPane::Body;
    }

    pub fn cycle_page(&mut self, forward: bool, is_split: bool) {
        let movement = if forward { RowMove::Down } else { RowMove::Up };
        self.rail_index = movement.applied(self.rail_index, ConfigPageId::ALL.len());
        self.open_page(self.active_rail_page());
        if !is_split {
            self.pane = ConfigPane::Body;
        }
    }

    pub fn normalize_layout(&mut self, is_split: bool) {
        if !is_split && self.route != ConfigRoute::Hub {
            self.pane = ConfigPane::Body;
        }
    }

    pub(super) fn leave_page(&mut self, is_split: bool) {
        self.pane = ConfigPane::Rail;
        if !is_split {
            self.route = ConfigRoute::Hub;
            self.reset_scroll_offsets();
            self.rebuild_items(self.rail_index);
        }
    }

    pub fn focus_body(&mut self) {
        if self.route == ConfigRoute::Hub || self.pane == ConfigPane::Rail {
            self.open_page(self.active_rail_page());
        }
        self.pane = ConfigPane::Body;
    }

    pub fn show_error(&mut self, message: String) {
        self.message = Some(message);
        self.message_is_error = true;
    }

    pub fn show_message(&mut self, message: String) {
        self.message = Some(message);
        self.message_is_error = false;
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
            .map(|item| item.label.clone())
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
}

fn page_index(page: ConfigPageId) -> usize {
    ConfigPageId::ALL
        .iter()
        .position(|candidate| *candidate == page)
        .unwrap_or(0)
}
