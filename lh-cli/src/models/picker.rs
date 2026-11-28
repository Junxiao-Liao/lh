use lh_core::{ModelEntry, WriteScope};

use crate::{
    composer::Editor,
    config::{ConfigPageId, ConfigRoute},
    selection::Selection,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerContinuation {
    Close,
    ReturnToConfig {
        route: ConfigRoute,
        scope: WriteScope,
        onboarding_entry_page: Option<ConfigPageId>,
    },
    ReturnToOnboarding,
    EnterAutoMode,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelPickerTarget {
    SessionModel {
        continuation: PickerContinuation,
    },
    ConfigKey {
        key: String,
        label: String,
        continuation: PickerContinuation,
    },
    AutoModeReviewer,
}

impl ModelPickerTarget {
    pub fn continuation(&self) -> PickerContinuation {
        match self {
            Self::SessionModel { continuation } | Self::ConfigKey { continuation, .. } => {
                continuation.clone()
            }
            Self::AutoModeReviewer => PickerContinuation::Close,
        }
    }
}

pub struct ModelPicker {
    pub target: ModelPickerTarget,
    pub active_model: Option<String>,
    pub providers: Vec<String>,
    pub warnings: Vec<String>,
    pub models: Vec<(String, ModelEntry)>,
    pub selection: Selection,
    pub search_editor: Editor,
    pub scope: WriteScope,
    pub loading: bool,
}

impl ModelPicker {
    pub fn loading(
        target: ModelPickerTarget,
        active_model: Option<String>,
        providers: Vec<String>,
        scope: WriteScope,
    ) -> Self {
        Self {
            target,
            active_model,
            providers,
            warnings: Vec::new(),
            models: Vec::new(),
            selection: Selection::new(Vec::new()),
            search_editor: Editor::new(),
            scope,
            loading: true,
        }
    }

    pub fn new(
        target: ModelPickerTarget,
        active_model: Option<String>,
        providers: Vec<String>,
        warnings: Vec<String>,
        models: Vec<(String, ModelEntry)>,
        scope: WriteScope,
    ) -> Self {
        let labels = models
            .iter()
            .map(|(provider, entry)| model_label(provider, entry, active_model.as_deref()))
            .collect();
        Self {
            target,
            active_model,
            providers,
            warnings,
            models,
            selection: Selection::new(labels),
            search_editor: Editor::new(),
            scope,
            loading: false,
        }
    }

    pub fn toggle_scope(&mut self) {
        self.scope = match self.scope {
            WriteScope::Project => WriteScope::Global,
            WriteScope::Global => WriteScope::Project,
        };
    }

    pub fn has_query(&self) -> bool {
        !self.search_editor.text().trim().is_empty()
    }

    pub fn show_list(&self) -> bool {
        self.has_query() || self.models.len() <= 12
    }

    pub fn set_filter(&mut self, filter: &str) {
        self.search_editor.set_text(filter);
        self.selection.set_filter(filter);
    }

    pub fn sync_filter(&mut self) {
        self.selection.set_filter(&self.search_editor.text());
    }

    pub fn move_up(&mut self) {
        if self.show_list() {
            self.selection.move_up();
        }
    }

    pub fn move_down(&mut self) {
        if self.show_list() {
            self.selection.move_down();
        }
    }

    pub fn move_page_up(&mut self) {
        if self.show_list() {
            self.selection.move_page_up(8);
        }
    }

    pub fn move_page_down(&mut self) {
        if self.show_list() {
            self.selection.move_page_down(8);
        }
    }

    pub fn selected_reference(&self) -> Option<String> {
        if !self.show_list() {
            return None;
        }
        self.selection
            .selected_index()
            .and_then(|index| self.models.get(index))
            .map(|(provider, model)| format!("{provider}/{}", model.id))
    }

    pub fn title(&self) -> String {
        match &self.target {
            ModelPickerTarget::SessionModel { .. } => "select model".to_owned(),
            ModelPickerTarget::ConfigKey { label, .. } => format!("select model · {label}"),
            ModelPickerTarget::AutoModeReviewer => "auto mode · choose reviewer model".to_owned(),
        }
    }
}

fn model_label(provider: &str, model: &ModelEntry, active: Option<&str>) -> String {
    let reference = format!("{provider}/{}", model.id);
    let prefix = if active == Some(reference.as_str()) {
        "● "
    } else {
        ""
    };
    let name_part = match model.display_name.as_deref() {
        Some(name) if !name.is_empty() && name != model.id => format!(" · {name}"),
        _ => String::new(),
    };
    let ctx_part = match model.context_window {
        Some(window) => format!(" · {}", format_context(window)),
        None => String::new(),
    };
    format!("{prefix}{reference}{name_part}{ctx_part}")
}

fn format_context(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        format!("{:.1}M ctx", tokens as f64 / 1_000_000.0)
    } else if tokens >= 1_000 {
        format!("{}k ctx", tokens / 1_000)
    } else {
        format!("{tokens} ctx")
    }
}
