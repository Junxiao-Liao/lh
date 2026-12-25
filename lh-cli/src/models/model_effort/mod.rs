mod actions;

use lh_core::api::config::WriteScope;
use lh_core::api::models::ModelEntry;
use rust_i18n::t;

use crate::{
    composer::Editor,
    models::{
        cascade::ModelSlot,
        catalog::ModelCatalog,
        effort::{clamp_effort, format_effort},
        picker::PickerContinuation,
        strings::{INHERIT_ROW, SKIP_AUTO_ROW, SLOT_PRIMARY, UNSET},
    },
    selection::Selection,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelEffortStage {
    ChooseModel,
    ChooseEffort,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChosenEffort {
    pub value: f64,
    pub name: String,
}

impl ChosenEffort {
    pub fn config_entry(&self, slot: ModelSlot) -> (String, String) {
        (slot.effort_key().to_owned(), format_effort(self.value))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ModelEffortCommit {
    Inherit {
        slot: ModelSlot,
    },
    Set {
        slot: ModelSlot,
        model: String,
        effort: Option<ChosenEffort>,
    },
}

pub enum PickerRow<'a> {
    SkipAutoMode,
    Inherit,
    Model {
        provider: &'a str,
        entry: &'a ModelEntry,
    },
}

#[derive(Clone, Debug)]
pub struct ModelEffortPicker {
    pub slot: ModelSlot,
    pub continuation: PickerContinuation,
    pub scope: WriteScope,
    pub loading: bool,
    pub stage: ModelEffortStage,
    pub first_stage: ModelEffortStage,
    pub providers: Vec<String>,
    pub warnings: Vec<String>,
    pub models: Vec<(String, ModelEntry)>,
    pub selection: Selection,
    pub list_scroll: Option<usize>,
    pub search_editor: Editor,
    pub active_model: Option<String>,
    pub inherited_summary: Option<String>,
    pub has_inherit_row: bool,
    pub effort: f64,
    pub effort_editor: Editor,
    pub numeric_mode: bool,
}

pub struct ModelPickerInit {
    pub slot: ModelSlot,
    pub active_model: Option<String>,
    pub inherited_summary: Option<String>,
    pub initial_effort: f64,
    pub providers: Vec<String>,
    pub scope: WriteScope,
    pub stage: ModelEffortStage,
    pub continuation: PickerContinuation,
}

impl ModelEffortPicker {
    pub fn loading(init: ModelPickerInit) -> Self {
        let effort = clamp_effort(init.initial_effort);
        let mut effort_editor = Editor::new();
        effort_editor.set_text(&format_effort(effort));
        let mut picker = Self {
            slot: init.slot,
            continuation: init.continuation,
            scope: init.scope,
            loading: true,
            stage: init.stage,
            first_stage: init.stage,
            providers: init.providers,
            warnings: Vec::new(),
            models: Vec::new(),
            selection: Selection::new(Vec::new()),
            list_scroll: None,
            search_editor: Editor::new(),
            active_model: init.active_model,
            inherited_summary: init.inherited_summary,
            has_inherit_row: init.slot != ModelSlot::Primary,
            effort,
            effort_editor,
            numeric_mode: false,
        };
        picker.selection = Selection::new(picker.searchable_rows());
        picker
    }

    pub fn set_catalog(&mut self, catalog: ModelCatalog) {
        self.loading = false;
        self.providers = catalog.providers;
        self.warnings = catalog.warnings;
        self.models = catalog.entries;
        self.selection = Selection::new(self.searchable_rows());
        self.list_scroll = None;
        let search = self.search_editor.text();
        if !search.trim().is_empty() {
            self.selection.set_filter(&search);
        } else if let Some(position) = self.active_model.as_ref().and_then(|active| {
            self.models
                .iter()
                .position(|(provider, entry)| format!("{provider}/{}", entry.id) == *active)
        }) {
            self.selection
                .select_position(position + self.leading_rows());
        }
    }

    pub fn row_at(&self, index: usize) -> Option<PickerRow<'_>> {
        if self.offers_skip() && index == 0 {
            return Some(PickerRow::SkipAutoMode);
        }
        if self.has_inherit_row && index + 1 == self.leading_rows() {
            return Some(PickerRow::Inherit);
        }
        self.models
            .get(index.checked_sub(self.leading_rows())?)
            .map(|(provider, entry)| PickerRow::Model { provider, entry })
    }

    pub fn inherit_label(&self) -> String {
        let parent = self
            .slot
            .parent()
            .map_or_else(|| t!(SLOT_PRIMARY).to_string(), ModelSlot::label);
        t!(INHERIT_ROW, parent = parent).to_string()
    }

    fn searchable_rows(&self) -> Vec<String> {
        let skip = self.offers_skip().then(|| t!(SKIP_AUTO_ROW).to_string());
        let inherit = self.has_inherit_row.then(|| {
            let summary = self
                .inherited_summary
                .clone()
                .unwrap_or_else(|| t!(UNSET).to_string());
            format!("{} {summary}", self.inherit_label())
        });
        skip.into_iter()
            .chain(inherit)
            .chain(self.models.iter().map(|(provider, entry)| {
                let display_name = entry.display_name.as_deref().unwrap_or_default();
                format!("{provider}/{} {display_name}", entry.id)
            }))
            .collect()
    }
}
