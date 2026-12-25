use crate::{
    config::{
        extension_drawer::{ExtensionDrawerField, ExtensionDrawerState},
        model::{ConfigEdit, ConfigItemAction, ConfigOutcome, ConfigPane, ConfigRoute},
        strings,
        surface::ConfigSurface,
    },
    models::model_effort_hints,
    ui::tr,
};

type Hint = (&'static str, String);

fn hint(key: &'static str, label: &str) -> Hint {
    (key, tr(label))
}

pub(super) fn key_hints(surface: &ConfigSurface, is_split: bool) -> Vec<Hint> {
    let move_rows = hint("↑↓", strings::ACTION_MOVE);
    let cancel = hint("esc", strings::ACTION_CANCEL);
    match &surface.edit {
        Some(ConfigEdit::ModelEffort(picker)) => model_effort_hints(picker),
        Some(ConfigEdit::ExtensionDrawer(drawer)) if !drawer.is_editing_text() => {
            std::iter::once(move_rows)
                .chain(drawer_hints(drawer))
                .chain([hint("esc", strings::ACTION_BACK)])
                .collect()
        }
        Some(ConfigEdit::ConfirmRevoke(_)) => {
            vec![hint("enter", strings::ACTION_REVOKE), cancel]
        }
        Some(_) => vec![hint("enter", strings::ACTION_SAVE), cancel],
        None if surface.inline_choice.is_some() => vec![
            hint("↑↓", strings::ACTION_CHOOSE),
            hint("enter", strings::ACTION_SELECT),
            cancel,
        ],
        None => page_hints(surface, is_split),
    }
}

fn drawer_hints(drawer: &ExtensionDrawerState) -> Vec<Hint> {
    if drawer.server_form_is_open() {
        return vec![if drawer.server_form_steps_transport() {
            hint("←→", strings::ACTION_CHANGE)
        } else {
            hint("enter", strings::ACTION_EDIT)
        }];
    }
    match drawer.fields.get(drawer.focused_field) {
        Some(ExtensionDrawerField::McpServer { .. }) if drawer.focused_server_is_removed() => {
            vec![hint("ctrl+r", strings::ACTION_RESTORE)]
        }
        Some(ExtensionDrawerField::McpServer { .. }) => {
            let remove = drawer
                .focused_server_can_be_removed()
                .then(|| hint("ctrl+r", strings::ACTION_REMOVE));
            [
                hint("space", strings::ACTION_ON_OFF),
                hint("enter", strings::ACTION_EDIT),
            ]
            .into_iter()
            .chain(remove)
            .collect()
        }
        Some(ExtensionDrawerField::AddMcpServer) => vec![hint("enter", strings::ACTION_ADD)],
        Some(ExtensionDrawerField::Enabled | ExtensionDrawerField::ConfigBool { .. }) => {
            vec![hint("enter", strings::ACTION_ON_OFF)]
        }
        Some(ExtensionDrawerField::ConfigEnum { .. }) => vec![hint("←→", strings::ACTION_CHANGE)],
        Some(ExtensionDrawerField::ConfigText { .. } | ExtensionDrawerField::Secret { .. }) => {
            vec![hint("enter", strings::ACTION_EDIT)]
        }
        None => Vec::new(),
    }
}

fn page_hints(surface: &ConfigSurface, is_split: bool) -> Vec<Hint> {
    let mut hints = vec![
        hint("tab", strings::ACTION_SECTIONS),
        hint("↑↓", strings::ACTION_MOVE),
    ];
    if is_split {
        hints.push(hint("←→", strings::ACTION_PANE_VALUE));
    }
    if surface.pane == ConfigPane::Rail {
        hints.push(hint("enter", strings::ACTION_OPEN));
    } else if let Some(item) = surface.selected_item() {
        let space = item
            .space_action
            .is_some()
            .then(|| hint("space", strings::ACTION_ON_OFF));
        let enter = enter_action(surface, &item.action).map(|label| hint("enter", label));
        let reset = item
            .reset_key
            .is_some()
            .then(|| hint("ctrl+r", strings::ACTION_RESET));
        hints.extend(space.into_iter().chain(enter).chain(reset));
    }
    let closes = surface.route == ConfigRoute::Hub || surface.pane == ConfigPane::Rail;
    hints.push(hint(
        "esc",
        if closes {
            strings::ACTION_CLOSE
        } else {
            strings::ACTION_BACK
        },
    ));
    hints
}

fn enter_action(surface: &ConfigSurface, action: &ConfigItemAction) -> Option<&'static str> {
    match action {
        ConfigItemAction::PickModelSlot(_)
        | ConfigItemAction::EditText { .. }
        | ConfigItemAction::PickChoice { .. }
        | ConfigItemAction::PickModelProtocol { .. } => Some(strings::ACTION_CHANGE),
        ConfigItemAction::ToggleBool { .. }
        | ConfigItemAction::ToggleToolInList { .. }
        | ConfigItemAction::ToggleExtensionEnabled { .. } => Some(strings::ACTION_ON_OFF),
        ConfigItemAction::UseAllInstalled { key } => {
            let changes = !matches!(surface.use_all_installed_outcome(key), ConfigOutcome::None);
            changes.then_some(strings::ACTION_RESET)
        }
        ConfigItemAction::RevokeGrant(_) => Some(strings::ACTION_REVOKE),
        ConfigItemAction::AddExtension | ConfigItemAction::AddModelProtocolOverride => {
            Some(strings::ACTION_ADD)
        }
        ConfigItemAction::OpenExtensionConfig(_) => Some(strings::ACTION_OPEN),
        ConfigItemAction::InfoOnly
        | ConfigItemAction::SectionHeader
        | ConfigItemAction::SelectOnly => None,
    }
}
