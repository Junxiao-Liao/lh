use std::path::PathBuf;

use lh_core::api::skills::{SkillDiagnostic, SkillSource};
use rust_i18n::t;

use super::{slash_available, strings};

#[derive(Clone, Debug)]
pub struct SkillRow {
    pub name: String,
    pub invocation: Option<String>,
    pub description: String,
    pub source: SkillSource,
    pub path: Option<PathBuf>,
    pub unavailable_reason: Option<String>,
}

pub struct SkillsView {
    pub rows: Vec<SkillRow>,
    pub diagnostics: Vec<SkillDiagnostic>,
    pub selected: usize,
    pub scroll_offset: Option<usize>,
    pub notice: Option<(String, bool)>,
}

impl SkillsView {
    pub fn new(catalog: &lh_core::api::skills::SkillCatalog) -> Self {
        let mut rows: Vec<SkillRow> = catalog
            .summaries
            .iter()
            .map(|summary| {
                let invocable = slash_available(&summary.name);
                let unavailable_reason = if invocable {
                    None
                } else if crate::commands::find(&summary.name).is_some() {
                    Some(t!(strings::UNAVAILABLE_COMMAND).to_string())
                } else {
                    Some(t!(strings::UNAVAILABLE_INVALID).to_string())
                };
                SkillRow {
                    name: summary.name.clone(),
                    invocation: invocable.then(|| format!("/{}", summary.name)),
                    description: summary.description.clone(),
                    source: summary.source,
                    path: summary.path.clone(),
                    unavailable_reason,
                }
            })
            .collect();
        rows.sort_by(|left, right| {
            source_rank(left.source)
                .cmp(&source_rank(right.source))
                .then_with(|| left.name.cmp(&right.name))
        });
        Self {
            rows,
            diagnostics: catalog.diagnostics.clone(),
            selected: 0,
            scroll_offset: None,
            notice: None,
        }
    }

    pub fn refresh(&mut self, catalog: &lh_core::api::skills::SkillCatalog) {
        let selected_name = self.selected_row().map(|row| row.name.clone());
        let scroll_offset = self.scroll_offset;
        let refreshing = matches!(&self.notice, Some((_, true)));
        *self = Self::new(catalog);
        if refreshing {
            self.notice = Some((t!(strings::REFRESHED).to_string(), false));
        }
        if let Some(name) = selected_name
            && let Some(position) = self.rows.iter().position(|row| row.name == name)
        {
            self.selected = position;
            self.scroll_offset = scroll_offset;
        }
    }

    pub fn selected_row(&self) -> Option<&SkillRow> {
        self.rows.get(self.selected)
    }

    pub fn selected_invocation(&self) -> Option<&str> {
        self.selected_row()?.invocation.as_deref()
    }

    pub fn move_up(&mut self) {
        if self.rows.is_empty() {
            return;
        }
        self.selected = self.selected.checked_sub(1).unwrap_or(self.rows.len() - 1);
        self.scroll_offset = None;
    }

    pub fn move_down(&mut self) {
        if self.rows.is_empty() {
            return;
        }
        self.selected = (self.selected + 1) % self.rows.len();
        self.scroll_offset = None;
    }

    pub fn move_page_up(&mut self, page: usize) {
        self.selected = self.selected.saturating_sub(page.max(1));
        self.scroll_offset = None;
    }

    pub fn move_page_down(&mut self, page: usize) {
        if self.rows.is_empty() {
            return;
        }
        self.selected = (self.selected + page.max(1)).min(self.rows.len() - 1);
        self.scroll_offset = None;
    }

    pub fn select(&mut self, index: usize) {
        if self.rows.is_empty() {
            self.selected = 0;
        } else {
            self.selected = index.min(self.rows.len() - 1);
        }
    }

    pub fn scroll_by(&mut self, up: bool, amount: usize) {
        let current = self.scroll_offset.unwrap_or(0);
        self.scroll_offset = Some(if up {
            current.saturating_sub(amount)
        } else {
            current.saturating_add(amount)
        });
    }

    pub fn set_scroll(&mut self, offset: usize) {
        self.scroll_offset = Some(offset);
    }

    pub fn set_notice(&mut self, text: String, pending: bool) {
        self.notice = Some((text, pending));
    }

    pub fn clear_notice(&mut self) {
        self.notice = None;
    }

    pub fn clamp_scroll(&mut self, max_offset: usize) {
        if let Some(offset) = &mut self.scroll_offset {
            *offset = (*offset).min(max_offset);
        }
    }
}

fn source_rank(source: SkillSource) -> usize {
    match source {
        SkillSource::Project => 0,
        SkillSource::User => 1,
        SkillSource::Builtin => 2,
    }
}
