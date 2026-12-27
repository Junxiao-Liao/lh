use lh_core::api::config::WriteScope;
use rust_i18n::t;

use super::{ExtensionDrawerField, ExtensionDrawerState};
use crate::{
    composer::Editor,
    config::{
        mcp_servers::{McpServerField, McpServerList},
        strings,
    },
};

impl ExtensionDrawerState {
    pub fn set_scope(&mut self, scope: WriteScope) {
        self.scope = scope;
        if let Some(servers) = &mut self.mcp_servers {
            if servers.form.is_some() {
                self.editor = None;
                servers.move_new_server_to(scope);
            }
            self.refresh_server_rows();
        }
    }

    pub fn server_form_is_open(&self) -> bool {
        self.mcp_servers
            .as_ref()
            .is_some_and(|servers| servers.form.is_some())
    }

    pub fn open_server_name(&self) -> Option<String> {
        self.mcp_servers
            .as_ref()?
            .open_entry()
            .map(crate::config::mcp_servers::McpServerEntry::shown_name)
    }

    pub fn focused_server(&self) -> Option<usize> {
        match self.fields.get(self.focused_field) {
            Some(ExtensionDrawerField::McpServer { index }) if !self.server_form_is_open() => {
                Some(*index)
            }
            _ => None,
        }
    }

    pub fn focused_server_can_be_removed(&self) -> bool {
        self.focused_server().is_some_and(|index| {
            self.mcp_servers
                .as_ref()
                .is_some_and(|servers| servers.can_remove(index, self.scope))
        })
    }

    pub fn focused_server_is_removed(&self) -> bool {
        self.focused_server()
            .zip(self.mcp_servers.as_ref())
            .and_then(|(index, servers)| servers.entry(index))
            .is_some_and(|entry| entry.removed)
    }

    pub fn remove_or_restore_focused_server(&mut self) -> Option<String> {
        let index = self.focused_server()?;
        let can_be_removed = self.focused_server_can_be_removed();
        let servers = self.mcp_servers.as_mut()?;
        if !can_be_removed {
            let name = servers.entry(index)?.shown_name();
            return Some(t!(strings::MCP_REMOVE_IN_GLOBAL_SCOPE, name = name).to_string());
        }
        servers.remove_or_restore(index);
        self.refresh_server_rows();
        None
    }

    pub(super) fn refresh_server_rows(&mut self) {
        let Some(servers) = &self.mcp_servers else {
            return;
        };
        self.fields.retain(|field| {
            !matches!(
                field,
                ExtensionDrawerField::McpServer { .. } | ExtensionDrawerField::AddMcpServer
            )
        });
        self.fields.extend(
            servers
                .visible(self.scope)
                .into_iter()
                .map(|index| ExtensionDrawerField::McpServer { index })
                .chain([ExtensionDrawerField::AddMcpServer]),
        );
        self.focused_field = self.focused_field.min(self.fields.len().saturating_sub(1));
    }

    pub(super) fn toggle_server(&mut self, index: usize) {
        if let Some(servers) = &mut self.mcp_servers {
            servers.toggle_enabled(index, self.scope);
        }
        self.refresh_server_rows();
    }

    pub(super) fn open_server(&mut self, index: usize) {
        if let Some(servers) = &mut self.mcp_servers {
            servers.open(index, self.scope);
        }
    }

    pub(super) fn add_server(&mut self) {
        if let Some(servers) = &mut self.mcp_servers {
            servers.open_new(self.scope);
            self.editor = Some(Editor::new());
        }
    }

    pub(super) fn close_server_form(&mut self) -> bool {
        let Some(form) = self.mcp_servers.as_ref().and_then(|servers| servers.form) else {
            return false;
        };
        if let Some(servers) = &mut self.mcp_servers {
            servers.close_form();
        }
        self.refresh_server_rows();
        let edited_row = self.fields.iter().position(|field| {
            matches!(field, ExtensionDrawerField::McpServer { index } if *index == form.entry)
        });
        self.focused_field = edited_row.unwrap_or(self.focused_field);
        true
    }

    pub fn server_form_steps_transport(&self) -> bool {
        self.mcp_servers
            .as_ref()
            .and_then(McpServerList::focused_form_field)
            == Some(McpServerField::Transport)
    }

    pub(super) fn step_server_form_value(&mut self) -> bool {
        let steps_transport = self.server_form_steps_transport();
        if steps_transport
            && let Some(draft) = self
                .mcp_servers
                .as_mut()
                .and_then(McpServerList::open_draft_mut)
        {
            draft.switch_transport();
        }
        steps_transport
    }

    pub(super) fn activate_server_form_field(&mut self) {
        if self.step_server_form_value() {
            return;
        }
        let Some((field, entry)) = self
            .mcp_servers
            .as_ref()
            .and_then(|servers| servers.focused_form_field().zip(servers.open_entry()))
        else {
            return;
        };
        let mut editor = Editor::new();
        editor.set_text(entry.draft.text(field));
        self.editor = Some(editor);
    }

    pub(super) fn set_server_form_text(&mut self, text: &str) {
        let Some(servers) = &mut self.mcp_servers else {
            return;
        };
        if let Some(field) = servers.focused_form_field()
            && let Some(draft) = servers.open_draft_mut()
        {
            draft.set_text(field, text);
        }
    }
}
