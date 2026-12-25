use std::path::PathBuf;

use lh_core::api::skills::{SkillCatalog, SkillSource};
use rust_i18n::t;

use super::{slash_available, strings};
use crate::search_list::SearchList;

pub struct SkillRow {
    pub name: String,
    pub detail: String,
    pub description: String,
    pub path: Option<PathBuf>,
    pub is_usable: bool,
}

pub struct SkillsView {
    pub rows: Vec<SkillRow>,
    pub list: SearchList,
}

impl SkillsView {
    pub fn new(catalog: &SkillCatalog) -> Self {
        let rows = skill_rows(catalog);
        let labels = rows
            .iter()
            .map(|row| format!("{} {}", row.name, row.description))
            .collect();
        Self {
            rows,
            list: SearchList::new(labels),
        }
    }

    pub fn refresh(&mut self, catalog: &SkillCatalog) {
        let selected_name = self.selected_row().map(|row| row.name.clone());
        let search = self.list.search.text();
        *self = Self::new(catalog);
        self.list.search_for(&search);
        let position = self
            .visible_rows()
            .iter()
            .position(|row| Some(&row.name) == selected_name.as_ref());
        if let Some(position) = position {
            self.list.selection.select_position(position);
        }
    }

    pub fn visible_rows(&self) -> Vec<&SkillRow> {
        self.list
            .selection
            .visible()
            .into_iter()
            .filter_map(|(index, _)| self.rows.get(index))
            .collect()
    }

    pub fn selected_row(&self) -> Option<&SkillRow> {
        self.rows.get(self.list.selection.selected_index()?)
    }
}

fn skill_rows(catalog: &SkillCatalog) -> Vec<SkillRow> {
    let mut summaries: Vec<_> = catalog.summaries.iter().collect();
    summaries.sort_by_key(|summary| (source_rank(summary.source), summary.name.as_str()));
    let skills = summaries.into_iter().map(|summary| {
        let first_line = summary
            .description
            .lines()
            .next()
            .unwrap_or_default()
            .trim();
        let problem = name_problem(&summary.name);
        SkillRow {
            name: format!("/{}", summary.name),
            is_usable: problem.is_none(),
            detail: problem.unwrap_or_else(|| first_line.to_owned()),
            description: summary.description.clone(),
            path: summary.path.clone(),
        }
    });
    let broken_files = catalog.diagnostics.iter().map(|problem| SkillRow {
        name: folder_name(&problem.path),
        detail: problem.detail.clone(),
        description: String::new(),
        path: Some(problem.path.clone()),
        is_usable: false,
    });
    skills.chain(broken_files).collect()
}

fn folder_name(path: &std::path::Path) -> String {
    path.parent()
        .and_then(std::path::Path::file_name)
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

fn name_problem(name: &str) -> Option<String> {
    if slash_available(name) {
        None
    } else if crate::commands::find(name).is_some() {
        Some(t!(strings::NAME_OF_A_COMMAND).to_string())
    } else {
        Some(t!(strings::NAME_NOT_USABLE).to_string())
    }
}

fn source_rank(source: SkillSource) -> usize {
    match source {
        SkillSource::Project => 0,
        SkillSource::User => 1,
        SkillSource::Builtin => 2,
    }
}
