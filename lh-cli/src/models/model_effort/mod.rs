mod actions;

use lh_core::api::config::WriteScope;
use lh_core::api::models::ModelEntry;
use rust_i18n::t;

use crate::{
    composer::Editor,
    models::{
        cascade::{ModelSlot, short_model_name},
        effort::{clamp_effort, format_effort},
        picker::PickerContinuation,
        strings::{ACTIVE_TAG, INHERIT_ITEM, SKIP_AUTO_ROW, SLOT_PRIMARY, UNSET},
    },
    selection::Selection,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelEffortStage {
    ChooseModel,
    ChooseEffort,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ModelEffortCommit {
    Inherit {
        slot: ModelSlot,
    },
    Set {
        slot: ModelSlot,
        model: String,
        effort: f64,
        effort_label: String,
    },
}

#[derive(Clone, Debug)]
pub struct ModelEffortPicker {
    pub slot: ModelSlot,
    pub continuation: PickerContinuation,
    pub scope: WriteScope,
    pub loading: bool,
    pub stage: ModelEffortStage,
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
    pub auto_mode_skip: bool,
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

pub struct ModelCatalog {
    pub providers: Vec<String>,
    pub warnings: Vec<String>,
    pub entries: Vec<(String, ModelEntry)>,
}

impl ModelEffortPicker {
    pub fn loading(init: ModelPickerInit) -> Self {
        let clamped = clamp_effort(init.initial_effort);
        let mut effort_editor = Editor::new();
        effort_editor.set_text(&format_effort(clamped));
        let has_inherit_row = init.slot != ModelSlot::Primary;
        let items = build_selection_items(
            init.slot,
            false,
            has_inherit_row,
            init.inherited_summary.as_deref(),
            &[],
            init.active_model.as_deref(),
        );
        Self {
            slot: init.slot,
            continuation: init.continuation,
            scope: init.scope,
            loading: true,
            stage: init.stage,
            providers: init.providers,
            warnings: Vec::new(),
            models: Vec::new(),
            selection: Selection::new(items),
            list_scroll: None,
            search_editor: Editor::new(),
            active_model: init.active_model,
            inherited_summary: init.inherited_summary,
            has_inherit_row,
            effort: clamped,
            effort_editor,
            numeric_mode: false,
            auto_mode_skip: false,
        }
    }

    pub fn new(init: ModelPickerInit, catalog: ModelCatalog) -> Self {
        let mut picker = Self::loading(init);
        picker.set_catalog(catalog.providers, catalog.warnings, catalog.entries);
        picker
    }

    pub fn set_catalog(
        &mut self,
        providers: Vec<String>,
        warnings: Vec<String>,
        models: Vec<(String, ModelEntry)>,
    ) {
        self.loading = false;
        self.providers = providers;
        self.warnings = warnings;
        self.models = models;
        let items = build_selection_items(
            self.slot,
            self.auto_mode_skip,
            self.has_inherit_row,
            self.inherited_summary.as_deref(),
            &self.models,
            self.active_model.as_deref(),
        );
        let filter = self.search_editor.text();
        let mut selection = Selection::new(items);
        if !filter.trim().is_empty() {
            selection.set_filter(&filter);
        } else if let Some(active) = &self.active_model
            && let Some(pos) = self
                .models
                .iter()
                .position(|(provider, entry)| format!("{provider}/{}", entry.id) == *active)
        {
            let offset = usize::from(self.has_inherit_row);
            selection.select_position(pos + offset);
        }
        self.selection = selection;
        self.list_scroll = None;
    }
}

pub(super) fn build_selection_items(
    slot: ModelSlot,
    skip_row: bool,
    has_inherit_row: bool,
    inherited_summary: Option<&str>,
    models: &[(String, ModelEntry)],
    active_model: Option<&str>,
) -> Vec<String> {
    let mut items =
        Vec::with_capacity(models.len() + usize::from(has_inherit_row) + usize::from(skip_row));
    if skip_row {
        items.push(t!(SKIP_AUTO_ROW).to_string());
    }
    if has_inherit_row {
        let parent_name = slot
            .parent()
            .map(|parent| parent.label().to_ascii_lowercase())
            .unwrap_or_else(|| t!(SLOT_PRIMARY).to_ascii_lowercase());
        let unset = t!(UNSET).to_string();
        let summary = inherited_summary.unwrap_or(&unset);
        items.push(t!(INHERIT_ITEM, parent = parent_name, summary = summary).to_string());
    }
    for (provider, entry) in models {
        let reference = format!("{provider}/{}", entry.id);
        let short = short_model_name(&reference);
        let active_tag = if active_model == Some(reference.as_str()) {
            format!("{} ", t!(ACTIVE_TAG))
        } else {
            String::new()
        };
        let display = entry
            .display_name
            .as_deref()
            .filter(|name| !name.is_empty() && *name != entry.id)
            .unwrap_or("");
        items.push(format!("{active_tag}{reference} {short} {display}"));
    }
    items
}
