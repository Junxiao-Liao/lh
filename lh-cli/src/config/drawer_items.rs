use lh_core::api::config::WriteScope;
use lh_core::api::extensions::ConfigKeyDecl;

use super::{
    extension_drawer::{ExtensionDrawerField, ExtensionDrawerState},
    extension_view::ExtensionSecretSummary,
    mcp_servers::{McpServerEntry, McpServerField, McpServerList},
    model::{ConfigItem, ConfigItemAction, ValueTone},
    pages_core::on_off,
    strings,
};
use crate::ui::{glyphs, tr, tr_replace};

struct FieldText {
    shown: String,
    error: Option<String>,
}

pub(super) fn drawer_items(drawer: &ExtensionDrawerState) -> Vec<ConfigItem> {
    if let Some(servers) = open_form(drawer) {
        return server_form_items(servers);
    }
    let first_server = drawer.fields.iter().position(|field| {
        matches!(
            field,
            ExtensionDrawerField::McpServer { .. } | ExtensionDrawerField::AddMcpServer
        )
    });
    drawer
        .fields
        .iter()
        .enumerate()
        .flat_map(|(index, field)| {
            let heading = (Some(index) == first_server)
                .then(|| ConfigItem::heading(tr(strings::MCP_SECTION_SERVERS)));
            heading.into_iter().chain([field_item(drawer, field)])
        })
        .collect()
}

pub(super) fn drawer_selected_row(drawer: &ExtensionDrawerState) -> usize {
    open_form(drawer)
        .and_then(|servers| servers.form)
        .map_or(drawer.focused_field, |form| form.focused_field)
}

pub(super) fn drawer_edited_placeholder(drawer: &ExtensionDrawerState) -> Option<String> {
    if let Some(servers) = open_form(drawer) {
        return servers.focused_form_field()?.declaration().placeholder;
    }
    match drawer.fields.get(drawer.focused_field)? {
        ExtensionDrawerField::ConfigText { decl } => decl.placeholder.clone(),
        _ => None,
    }
}

fn open_form(drawer: &ExtensionDrawerState) -> Option<&McpServerList> {
    drawer
        .mcp_servers
        .as_ref()
        .filter(|servers| servers.form.is_some())
}

fn row(label: impl Into<String>) -> ConfigItem {
    ConfigItem::new(label, ConfigItemAction::SelectOnly)
}

fn field_item(drawer: &ExtensionDrawerState, field: &ExtensionDrawerField) -> ConfigItem {
    match field {
        ExtensionDrawerField::Enabled => enabled_item(drawer),
        ExtensionDrawerField::ConfigBool { decl } => {
            let (value, tone) = on_off(drawer.is_bool_on(&decl.name));
            row(shown_name(decl))
                .with_value(value, tone)
                .with_note(decl.description.clone().unwrap_or_default())
        }
        ExtensionDrawerField::ConfigEnum { decl } | ExtensionDrawerField::ConfigText { decl } => {
            let text = FieldText {
                shown: drawer
                    .config_values
                    .get(&decl.name)
                    .cloned()
                    .unwrap_or_default(),
                error: drawer.field_error(&decl.name),
            };
            text_item(decl, text)
        }
        ExtensionDrawerField::Secret { secret } => {
            secret_item(secret, drawer.secret_values.contains_key(&secret.name))
        }
        ExtensionDrawerField::McpServer { index } => drawer
            .mcp_servers
            .as_ref()
            .and_then(|servers| Some(server_item(servers, *index, servers.entry(*index)?)))
            .unwrap_or_else(|| row("")),
        ExtensionDrawerField::AddMcpServer => row(tr(strings::MCP_ADD_SERVER)),
    }
}

fn enabled_item(drawer: &ExtensionDrawerState) -> ConfigItem {
    let (value, tone) = if drawer.stays_off() {
        (
            format!("{} {}", glyphs::WARN, tr(strings::STATE_ON_AFTER_REQUIRED)),
            ValueTone::Warning,
        )
    } else {
        on_off(drawer.enabled)
    };
    row(tr(strings::EXT_LABEL_ENABLED))
        .with_value(value, tone)
        .with_note(drawer.about.clone())
}

fn shown_name(decl: &ConfigKeyDecl) -> &str {
    decl.label.as_deref().unwrap_or(&decl.name)
}

fn text_item(decl: &ConfigKeyDecl, text: FieldText) -> ConfigItem {
    let is_unset = text.shown.trim().is_empty();
    let (value, tone) = if is_unset && decl.required {
        required_value()
    } else if is_unset {
        (tr(strings::STATE_UNSET), ValueTone::Muted)
    } else if text.error.is_some() {
        (
            format!("{} {}", glyphs::WARN, text.shown),
            ValueTone::Warning,
        )
    } else if decl.options.is_empty() {
        (text.shown, ValueTone::Plain)
    } else {
        (format!("‹ {} ›", text.shown), ValueTone::Plain)
    };
    let error = text.error.filter(|_| !is_unset);
    let notes: Vec<String> = error
        .into_iter()
        .chain(decl.description.clone())
        .chain(limits(decl))
        .collect();
    row(shown_name(decl))
        .with_value(value, tone)
        .with_note(notes.join("\n"))
}

fn required_value() -> (String, ValueTone) {
    (
        format!("{} {}", glyphs::WARN, tr(strings::EXT_REQUIRED)),
        ValueTone::Warning,
    )
}

fn limits(decl: &ConfigKeyDecl) -> Option<String> {
    let default = decl
        .default
        .as_deref()
        .filter(|default| !default.is_empty())
        .map(|default| tr_replace(strings::EXT_DEFAULT, &[("{value}", default)]));
    let range = match (decl.min, decl.max) {
        (Some(min), Some(max)) => Some(tr_replace(
            strings::EXT_FROM_TO,
            &[("{min}", &min.to_string()), ("{max}", &max.to_string())],
        )),
        (Some(min), None) => Some(tr_replace(
            strings::EXT_AT_LEAST,
            &[("{min}", &min.to_string())],
        )),
        (None, Some(max)) => Some(tr_replace(
            strings::EXT_AT_MOST,
            &[("{max}", &max.to_string())],
        )),
        (None, None) => None,
    };
    let parts: Vec<String> = default.into_iter().chain(range).collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn secret_item(secret: &ExtensionSecretSummary, is_new: bool) -> ConfigItem {
    let (value, tone) = if is_new || secret.configured {
        (
            format!("{} {}", glyphs::ON, tr(strings::STATE_SAVED)),
            ValueTone::On,
        )
    } else if secret.required {
        required_value()
    } else {
        (tr(strings::STATE_UNSET), ValueTone::Muted)
    };
    let variable = tr_replace(strings::EXT_SECRET_VARIABLE, &[("{name}", &secret.env_var)]);
    let notes: Vec<String> = secret
        .description
        .clone()
        .into_iter()
        .chain([variable])
        .collect();
    row(secret.label.as_deref().unwrap_or(&secret.name))
        .with_value(value, tone)
        .with_note(notes.join("\n"))
}

fn server_item(servers: &McpServerList, index: usize, entry: &McpServerEntry) -> ConfigItem {
    let is_incomplete = servers.is_incomplete(index);
    let (state, tone) = if entry.removed {
        (
            format!("{} {}", glyphs::FAIL, tr(strings::MCP_STATE_REMOVED)),
            ValueTone::Warning,
        )
    } else if is_incomplete {
        (
            format!("{} {}", glyphs::WARN, tr(strings::MCP_STATE_INCOMPLETE)),
            ValueTone::Warning,
        )
    } else {
        on_off(entry.draft.enabled)
    };
    let notes = [
        entry.draft.target(),
        entry.draft.text(McpServerField::Description),
    ];
    row(entry.shown_name())
        .with_value(
            format!("{state} · {}", entry.draft.transport.as_str()),
            tone,
        )
        .with_note(notes.join("\n").trim().to_owned())
        .saved_in(Some(entry.scope))
}

fn server_form_items(servers: &McpServerList) -> Vec<ConfigItem> {
    let Some((form, entry)) = servers.form.zip(servers.open_entry()) else {
        return Vec::new();
    };
    let copies_global_server =
        !entry.is_new() && !entry.is_stored && entry.scope == WriteScope::Project;
    let heading =
        copies_global_server.then(|| ConfigItem::heading(tr(strings::MCP_PROJECT_COPY_DETAIL)));
    let fields = servers.form_fields().into_iter().map(|field| {
        let text = FieldText {
            shown: entry.draft.shown_text(field),
            error: servers.field_error(form.entry, field),
        };
        text_item(&field.declaration(), text)
    });
    heading.into_iter().chain(fields).collect()
}
