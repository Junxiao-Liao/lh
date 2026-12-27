use lh_core::api::config::WriteScope;
use lh_core::api::mcp::McpServerConfig;

use super::draft::{McpServerDraft, McpServerField};
use crate::{
    config::strings,
    ui::{tr, tr_replace},
};

#[derive(Clone, Debug)]
pub enum McpServerChange {
    Remove { scope: WriteScope, name: String },
    Put(Box<McpServerConfig>),
}

#[derive(Clone, Debug)]
pub struct McpServerEntry {
    pub scope: WriteScope,
    pub draft: McpServerDraft,
    pub removed: bool,
    pub is_stored: bool,
    starting_point: McpServerDraft,
}

impl McpServerEntry {
    fn stored(config: &McpServerConfig) -> Self {
        let draft = McpServerDraft::from_config(config);
        Self {
            scope: config.scope,
            starting_point: draft.clone(),
            draft,
            removed: false,
            is_stored: true,
        }
    }

    fn unsaved(scope: WriteScope, starting_point: McpServerDraft) -> Self {
        Self {
            scope,
            draft: starting_point.clone(),
            starting_point,
            removed: false,
            is_stored: false,
        }
    }

    fn is_changed(&self) -> bool {
        self.draft != self.starting_point
    }

    pub fn is_new(&self) -> bool {
        self.starting_point.name.is_empty()
    }

    pub fn shown_name(&self) -> String {
        if self.draft.name.is_empty() {
            tr(strings::MCP_NEW_SERVER)
        } else {
            self.draft.name.clone()
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct McpServerForm {
    pub entry: usize,
    pub focused_field: usize,
}

#[derive(Clone, Debug)]
pub struct McpServerList {
    entries: Vec<McpServerEntry>,
    pub form: Option<McpServerForm>,
}

impl McpServerList {
    pub fn from_saved(servers: &[McpServerConfig]) -> Self {
        Self {
            entries: servers.iter().map(McpServerEntry::stored).collect(),
            form: None,
        }
    }

    pub fn entry(&self, index: usize) -> Option<&McpServerEntry> {
        self.entries.get(index)
    }

    pub fn open_entry(&self) -> Option<&McpServerEntry> {
        let form = self.form?;
        self.entries.get(form.entry)
    }

    pub fn visible(&self, scope: WriteScope) -> Vec<usize> {
        let mut rows: Vec<(usize, &McpServerEntry)> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                entry.scope == scope
                    || (scope == WriteScope::Project && !self.is_overridden_in_project(entry))
            })
            .collect();
        rows.sort_by_key(|(_, entry)| (entry.is_new(), entry.starting_point.name.clone()));
        rows.into_iter().map(|(index, _)| index).collect()
    }

    fn is_overridden_in_project(&self, global: &McpServerEntry) -> bool {
        self.entries.iter().any(|entry| {
            entry.scope == WriteScope::Project && entry.draft.name == global.draft.name
        })
    }

    pub fn open_new(&mut self, scope: WriteScope) {
        self.entries
            .push(McpServerEntry::unsaved(scope, McpServerDraft::blank()));
        self.form = Some(McpServerForm {
            entry: self.entries.len() - 1,
            focused_field: 0,
        });
    }

    pub fn open(&mut self, index: usize, scope: WriteScope) {
        if self.restore(index) {
            return;
        }
        self.form = Some(McpServerForm {
            entry: self.editable_in(index, scope),
            focused_field: 0,
        });
    }

    pub fn close_form(&mut self) {
        if let Some(form) = self.form.take() {
            self.drop_if_untouched(form.entry);
        }
    }

    pub fn toggle_enabled(&mut self, index: usize, scope: WriteScope) {
        if self.restore(index) {
            return;
        }
        let index = self.editable_in(index, scope);
        if let Some(entry) = self.entries.get_mut(index) {
            entry.draft.enabled = !entry.draft.enabled;
        }
        self.drop_if_untouched(index);
    }

    pub fn can_remove(&self, index: usize, scope: WriteScope) -> bool {
        self.entry(index).is_some_and(|entry| entry.scope == scope)
    }

    pub fn remove_or_restore(&mut self, index: usize) {
        if self.restore(index) {
            return;
        }
        match self.entries.get_mut(index) {
            Some(entry) if entry.is_stored => entry.removed = true,
            Some(_) => {
                self.entries.remove(index);
            }
            None => {}
        }
    }

    pub fn move_new_server_to(&mut self, scope: WriteScope) {
        let Some(form) = self.form else {
            return;
        };
        match self.entries.get_mut(form.entry) {
            Some(entry) if entry.is_new() => entry.scope = scope,
            _ => self.close_form(),
        }
    }

    pub fn form_fields(&self) -> Vec<McpServerField> {
        self.open_entry()
            .map_or_default(|entry| entry.draft.fields(entry.is_new()))
    }

    pub fn focused_form_field(&self) -> Option<McpServerField> {
        let form = self.form?;
        self.form_fields().get(form.focused_field).copied()
    }

    pub fn open_draft_mut(&mut self) -> Option<&mut McpServerDraft> {
        let form = self.form?;
        self.entries
            .get_mut(form.entry)
            .map(|entry| &mut entry.draft)
    }

    pub fn field_error(&self, index: usize, field: McpServerField) -> Option<String> {
        let entry = self.entry(index)?;
        entry.draft.field_error(field).or_else(|| {
            (field == McpServerField::Name && self.name_is_taken(index)).then(|| {
                tr_replace(
                    strings::MCP_ERROR_NAME_TAKEN,
                    &[
                        ("{scope}", entry.scope.as_str()),
                        ("{name}", &entry.draft.name),
                    ],
                )
            })
        })
    }

    pub fn is_incomplete(&self, index: usize) -> bool {
        self.entry(index).is_some_and(|entry| {
            !entry.removed
                && entry.is_changed()
                && (!entry.draft.is_complete() || self.name_is_taken(index))
        })
    }

    pub fn incomplete_names(&self) -> Vec<String> {
        self.entries
            .iter()
            .enumerate()
            .filter(|(index, _)| self.is_incomplete(*index))
            .map(|(_, entry)| entry.shown_name())
            .collect()
    }

    pub fn changes(&self) -> Vec<McpServerChange> {
        let removals = self
            .entries
            .iter()
            .filter(|entry| entry.removed)
            .map(|entry| McpServerChange::Remove {
                scope: entry.scope,
                name: entry.starting_point.name.clone(),
            });
        let saved = self
            .entries
            .iter()
            .enumerate()
            .filter(|(index, entry)| {
                !entry.removed && entry.is_changed() && !self.is_incomplete(*index)
            })
            .filter_map(|(_, entry)| entry.draft.to_config(entry.scope))
            .map(|config| McpServerChange::Put(Box::new(config)));
        removals.chain(saved).collect()
    }

    fn name_is_taken(&self, index: usize) -> bool {
        let Some(entry) = self.entry(index) else {
            return false;
        };
        entry.is_new()
            && !entry.draft.name.is_empty()
            && self.entries.iter().enumerate().any(|(other, candidate)| {
                other != index
                    && !candidate.removed
                    && candidate.scope == entry.scope
                    && candidate.draft.name == entry.draft.name
            })
    }

    fn restore(&mut self, index: usize) -> bool {
        self.entries
            .get_mut(index)
            .is_some_and(|entry| std::mem::take(&mut entry.removed))
    }

    fn editable_in(&mut self, index: usize, scope: WriteScope) -> usize {
        match self.entries.get(index) {
            Some(entry) if entry.scope != scope => {
                let copy = McpServerEntry::unsaved(scope, entry.draft.clone());
                self.entries.push(copy);
                self.entries.len() - 1
            }
            _ => index,
        }
    }

    fn drop_if_untouched(&mut self, index: usize) {
        if self
            .entry(index)
            .is_some_and(|entry| !entry.is_stored && !entry.is_changed())
        {
            self.entries.remove(index);
        }
    }
}
