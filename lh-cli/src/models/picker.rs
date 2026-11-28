use lh_core::ModelEntry;

use crate::selection::Selection;

pub struct ModelPicker {
    pub provider_id: String,
    pub models: Vec<ModelEntry>,
    pub selection: Selection,
}

impl ModelPicker {
    pub fn new(provider_id: &str, models: Vec<ModelEntry>) -> Self {
        let labels = models.iter().map(model_label).collect();
        Self {
            provider_id: provider_id.to_owned(),
            models,
            selection: Selection::new(labels),
        }
    }

    pub fn has_query(&self) -> bool {
        !self.selection.filter().trim().is_empty()
    }

    pub fn set_filter(&mut self, filter: &str) {
        self.selection.set_filter(filter);
    }

    pub fn move_up(&mut self) {
        if self.has_query() {
            self.selection.move_up();
        }
    }

    pub fn move_down(&mut self) {
        if self.has_query() {
            self.selection.move_down();
        }
    }

    pub fn selected_reference(&self) -> Option<String> {
        if !self.has_query() {
            return None;
        }
        self.selection
            .selected_index()
            .and_then(|index| self.models.get(index))
            .map(|model| format!("{}/{}", self.provider_id, model.id))
    }
}

fn model_label(model: &ModelEntry) -> String {
    let name = model.display_name.as_deref().unwrap_or(&model.id);
    match model.context_window {
        Some(window) => format!("{name} · {} · {window} ctx", model.id),
        None => format!("{name} · {}", model.id),
    }
}
