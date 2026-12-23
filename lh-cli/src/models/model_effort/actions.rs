use lh_core::api::config::WriteScope;
use lh_core::api::models::{ModelEntry, ThinkingValue, infer_thinking, select_level};

use super::{ModelEffortCommit, ModelEffortPicker, ModelEffortStage, build_selection_items};
use crate::{
    models::effort::{clamp_effort, effort_label, format_effort, index_to_effort_value},
    selection::Selection,
};

impl ModelEffortPicker {
    pub fn is_skip_selected(&self) -> bool {
        self.auto_mode_skip && self.selection.selected_index() == Some(0)
    }

    pub fn is_inherit_selected(&self) -> bool {
        self.has_inherit_row && self.selection.selected_index() == Some(self.leading_skip_rows())
    }

    fn leading_skip_rows(&self) -> usize {
        usize::from(self.auto_mode_skip)
    }

    fn leading_rows(&self) -> usize {
        usize::from(self.auto_mode_skip) + usize::from(self.has_inherit_row)
    }

    pub fn enable_auto_mode_skip(&mut self) {
        if self.auto_mode_skip {
            return;
        }
        self.auto_mode_skip = true;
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
        }
        self.selection = selection;
        self.list_scroll = None;
    }

    pub fn highlighted_model(&self) -> Option<(&str, &ModelEntry)> {
        let idx = self.selection.selected_index()?;
        let leading = self.leading_rows();
        if idx < leading {
            return None;
        }
        self.models
            .get(idx - leading)
            .map(|(provider, entry)| (provider.as_str(), entry))
    }

    pub fn highlighted_reference(&self) -> Option<String> {
        self.highlighted_model()
            .map(|(provider, entry)| format!("{provider}/{}", entry.id))
    }

    pub fn highlighted_levels(&self) -> Vec<String> {
        if self.is_inherit_selected() {
            return Vec::new();
        }
        if let Some((provider, entry)) = self.highlighted_model() {
            if !entry.thinking_levels.is_empty() {
                return entry.thinking_levels.clone();
            }
            let reference = format!("{provider}/{}", entry.id);
            return infer_thinking(&reference, None).0;
        }
        if let Some(active) = &self.active_model {
            return infer_thinking(active, None).0;
        }
        Vec::new()
    }

    pub fn highlighted_supports_reasoning(&self) -> bool {
        if self.is_inherit_selected() {
            return false;
        }
        if let Some((provider, entry)) = self.highlighted_model() {
            if entry.thinking_style.is_some() || !entry.thinking_levels.is_empty() {
                return true;
            }
            let reference = format!("{provider}/{}", entry.id);
            return !infer_thinking(&reference, None).0.is_empty();
        }
        self.active_model
            .as_deref()
            .is_some_and(|active| !infer_thinking(active, None).0.is_empty())
    }

    pub fn in_model_stage(&self) -> bool {
        self.stage == ModelEffortStage::ChooseModel
    }

    pub fn in_effort_stage(&self) -> bool {
        self.stage == ModelEffortStage::ChooseEffort
    }

    pub fn back_to_models(&mut self) {
        self.stage = ModelEffortStage::ChooseModel;
        self.numeric_mode = false;
    }

    pub fn highlighted_effort_options(&self) -> (Vec<String>, usize) {
        if self.is_inherit_selected() || !self.highlighted_supports_reasoning() {
            return (Vec::new(), 0);
        }
        let levels = self.highlighted_levels();
        if !levels.is_empty() {
            let mut options = Vec::with_capacity(levels.len() + 1);
            options.push("off".to_owned());
            options.extend(levels.iter().cloned());
            let selected = ThinkingValue::new(self.effort)
                .filter(|value| !value.is_off())
                .and_then(|value| select_level(value, &levels))
                .map(|index| index + 1)
                .unwrap_or(0);
            return (options, selected);
        }
        (Vec::new(), 0)
    }

    pub fn set_effort(&mut self, value: f64) {
        self.effort = clamp_effort(value);
        self.effort_editor.set_text(&format_effort(self.effort));
    }

    pub fn step_effort_left(&mut self) {
        if self.is_inherit_selected() || !self.highlighted_supports_reasoning() {
            return;
        }
        self.numeric_mode = false;
        let levels = self.highlighted_levels();
        if !levels.is_empty() {
            let (_, selected) = self.highlighted_effort_options();
            let next = selected.saturating_sub(1);
            self.set_effort(index_to_effort_value(next, &levels));
        } else {
            self.set_effort(self.effort - 0.25);
        }
    }

    pub fn step_effort_right(&mut self) {
        if self.is_inherit_selected() || !self.highlighted_supports_reasoning() {
            return;
        }
        self.numeric_mode = false;
        let levels = self.highlighted_levels();
        if !levels.is_empty() {
            let (options, selected) = self.highlighted_effort_options();
            let next = (selected + 1).min(options.len().saturating_sub(1));
            self.set_effort(index_to_effort_value(next, &levels));
        } else {
            self.set_effort(self.effort + 0.25);
        }
    }

    pub fn prepare_effort_focus(&mut self) {
        if self.highlighted_levels().is_empty() {
            self.numeric_mode = true;
            if self.effort_editor.text().trim().is_empty() {
                self.effort_editor.set_text(&format_effort(self.effort));
            }
        }
    }

    pub fn advance_to_effort_for_commit(&mut self) -> bool {
        if self.is_inherit_selected()
            || self.is_skip_selected()
            || self.stage != ModelEffortStage::ChooseModel
            || !self.highlighted_supports_reasoning()
        {
            return false;
        }
        self.stage = ModelEffortStage::ChooseEffort;
        self.prepare_effort_focus();
        true
    }

    pub fn toggle_scope(&mut self) {
        self.scope = match self.scope {
            WriteScope::Project => WriteScope::Global,
            WriteScope::Global => WriteScope::Project,
        };
    }

    pub fn sync_filter(&mut self) {
        let filter = self.search_editor.text();
        if filter != self.selection.filter() {
            self.selection.set_filter(&filter);
            self.list_scroll = None;
        }
    }

    pub fn set_list_scroll(&mut self, offset: usize) {
        self.list_scroll = Some(offset);
    }

    pub fn filter_input(&mut self, text: &str) {
        let cleaned = text.replace(['\r', '\n'], "");
        if cleaned.is_empty() {
            return;
        }
        self.search_editor.insert(&cleaned);
        self.sync_filter();
    }

    pub fn filter_backspace(&mut self) {
        self.search_editor.backspace();
        self.sync_filter();
    }

    pub fn effort_input(&mut self, text: &str) {
        let filtered: String = text
            .chars()
            .filter(|ch| ch.is_ascii_digit() || *ch == '.')
            .collect();
        if filtered.is_empty() {
            return;
        }
        if !self.numeric_mode {
            self.numeric_mode = true;
            self.effort_editor.clear();
        }
        self.effort_editor.insert(&filtered);
        self.sync_effort_from_editor();
    }

    pub fn effort_backspace(&mut self) {
        if !self.numeric_mode {
            return;
        }
        self.effort_editor.backspace();
        if self.effort_editor.text().is_empty() {
            self.effort = 0.0;
        } else {
            self.sync_effort_from_editor();
        }
    }

    pub fn sync_effort_from_editor(&mut self) {
        let raw = self.effort_editor.text();
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            self.effort = 0.0;
            return;
        }
        if let Ok(parsed) = trimmed.parse::<f64>()
            && parsed.is_finite()
        {
            self.effort = clamp_effort(parsed);
        }
    }

    pub fn move_up(&mut self) {
        self.list_scroll = None;
        self.selection.move_up();
    }

    pub fn move_down(&mut self) {
        self.list_scroll = None;
        self.selection.move_down();
    }

    pub fn move_page_up(&mut self) {
        self.list_scroll = None;
        self.selection.move_page_up(8);
    }

    pub fn move_page_down(&mut self) {
        self.list_scroll = None;
        self.selection.move_page_down(8);
    }

    pub fn commit(&self) -> Option<ModelEffortCommit> {
        if self.is_inherit_selected() {
            return Some(ModelEffortCommit::Inherit { slot: self.slot });
        }
        let model = self.highlighted_reference().or_else(|| {
            (self.stage == ModelEffortStage::ChooseEffort)
                .then(|| self.active_model.clone())
                .flatten()
        })?;
        let (effort, effort_label) = self.resolved_commit_effort();
        Some(ModelEffortCommit::Set {
            slot: self.slot,
            model,
            effort,
            effort_label,
        })
    }

    fn resolved_commit_effort(&self) -> (f64, String) {
        if !self.highlighted_supports_reasoning() {
            return (0.0, "off".to_owned());
        }
        let levels = self.highlighted_levels();
        if !levels.is_empty() && !self.numeric_mode {
            let (options, selected) = self.highlighted_effort_options();
            let value = index_to_effort_value(selected, &levels);
            let label = options
                .get(selected)
                .cloned()
                .unwrap_or_else(|| effort_label(value).to_owned());
            return (value, label);
        }
        let value = clamp_effort(self.effort);
        let label = if !levels.is_empty() {
            ThinkingValue::new(value)
                .filter(|v| !v.is_off())
                .and_then(|v| select_level(v, &levels))
                .and_then(|idx| levels.get(idx))
                .cloned()
                .unwrap_or_else(|| effort_label(value).to_owned())
        } else {
            format_effort(value)
        };
        (value, label)
    }
}
