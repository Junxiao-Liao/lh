use crate::{
    config::{
        model::{
            ConfigEdit, ConfigItemAction, ConfigOutcome, ConfigPageId, ConfigPane, ConfigRoute,
        },
        strings,
        surface::ConfigSurface,
    },
    ui::{CalloutTone, tr, tr_replace},
};

pub(super) fn build_callout(
    surface: &ConfigSurface,
    is_split: bool,
) -> Option<(CalloutTone, Option<String>, String)> {
    if let Some(message) = &surface.message {
        let tone = if surface.message_is_error {
            CalloutTone::Warning
        } else {
            CalloutTone::Info
        };
        return Some((tone, None, message.clone()));
    }
    match &surface.edit {
        Some(ConfigEdit::ModelEffort(picker)) => {
            return Some((CalloutTone::Info, None, picker.slot.description()));
        }
        Some(ConfigEdit::ExtensionDrawer(drawer)) => {
            if let Some(note) = &drawer.validation_note {
                return Some((CalloutTone::Warning, None, note.clone()));
            }
            return None;
        }
        Some(ConfigEdit::ConfirmRevoke(_)) => {
            return Some((
                CalloutTone::Warning,
                None,
                tr(strings::PROMPT_CONFIRM_REVOKE),
            ));
        }
        Some(_) => return None,
        None => {}
    }

    if is_split && surface.pane == ConfigPane::Rail {
        return Some((
            CalloutTone::Info,
            None,
            surface.active_rail_page().summary(),
        ));
    }

    let selected = surface.selected_item()?;
    let mut body = selected.description.clone();
    match &selected.action {
        ConfigItemAction::PickModelSlot(slot) => {
            if let Some(model_ref) =
                crate::models::resolve_slot(*slot, &surface.snapshot.keys).model
            {
                if !body.is_empty() {
                    body.push('\n');
                }
                body.push_str(&format!("{}: {model_ref}", selected.label));
            }
        }
        _ if crate::ui::display_width(&selected.value) > 24 => {
            if !body.is_empty() {
                body.push('\n');
            }
            body.push_str(&format!("{}: {}", selected.label, selected.value));
        }
        _ => {}
    }
    if surface.route == ConfigRoute::Page(ConfigPageId::Approvals)
        && matches!(
            &selected.action,
            ConfigItemAction::PickChoice { key, .. } if key == "approval.mode"
        )
        && let Some(range) = &surface.snapshot.sandbox_range
        && !range.is_empty()
    {
        let details = range.join("; ");
        body.push_str(&tr_replace(
            strings::CALLOUT_SANDBOX,
            &[("{details}", &details)],
        ));
    }
    if body.is_empty() {
        return None;
    }
    let tone = if selected.warning {
        CalloutTone::Warning
    } else {
        CalloutTone::Info
    };
    Some((tone, None, body))
}

pub(super) fn build_action_hints(
    surface: &ConfigSurface,
    is_split: bool,
) -> Vec<(&'static str, String)> {
    match &surface.edit {
        Some(ConfigEdit::ModelEffort(picker)) => model_effort_hints(picker),
        Some(ConfigEdit::ExtensionDrawer(drawer)) => extension_drawer_hints(drawer),
        Some(ConfigEdit::ConfirmRevoke(_)) => {
            vec![
                ("enter", tr(strings::ACTION_CONFIRM)),
                ("esc", tr(strings::ACTION_CANCEL)),
            ]
        }
        Some(_) => vec![
            ("enter", tr(strings::ACTION_SAVE)),
            ("ctrl+s", tr(strings::ACTION_SCOPE)),
            ("esc", tr(strings::ACTION_BACK)),
        ],
        None => {
            let mut hints = vec![
                ("tab", tr(strings::ACTION_SECTIONS)),
                ("↑↓", tr(strings::ACTION_MOVE)),
            ];
            if is_split {
                hints.push(("←→", tr(strings::ACTION_PANE_VALUE)));
            }
            if surface.pane == ConfigPane::Rail {
                hints.push(("enter", tr(strings::ACTION_OPEN)));
            } else if let Some(selected) = surface.selected_item() {
                let enter_label = match &selected.action {
                    ConfigItemAction::PickModelSlot(_) => {
                        if selected.inherited {
                            Some(tr(strings::ACTION_OVERRIDE))
                        } else {
                            Some(tr(strings::ACTION_CHANGE))
                        }
                    }
                    ConfigItemAction::ToggleBool { .. }
                    | ConfigItemAction::ToggleToolInList { .. } => Some(tr(strings::ACTION_TOGGLE)),
                    ConfigItemAction::UseAllInstalled { key } => {
                        if matches!(surface.use_all_installed_outcome(key), ConfigOutcome::None) {
                            None
                        } else {
                            Some(tr(strings::ACTION_RESET))
                        }
                    }
                    ConfigItemAction::OpenPage(_) => Some(tr(strings::ACTION_OPEN)),
                    ConfigItemAction::RevokeGrant(_) => Some(tr(strings::ACTION_REVOKE)),
                    ConfigItemAction::AddExtension | ConfigItemAction::AddModelProtocolOverride => {
                        Some(tr(strings::ACTION_ADD))
                    }
                    ConfigItemAction::OpenExtensionConfig(_) => {
                        Some(tr(strings::EXT_ACTION_CONFIGURE))
                    }
                    ConfigItemAction::ToggleExtensionEnabled { .. } => {
                        Some(tr(strings::ACTION_TOGGLE))
                    }
                    ConfigItemAction::EditText { .. }
                    | ConfigItemAction::PickChoice { .. }
                    | ConfigItemAction::PickModelProtocol { .. } => Some(tr(strings::ACTION_EDIT)),
                    ConfigItemAction::InfoOnly
                    | ConfigItemAction::SectionHeader
                    | ConfigItemAction::SelectOnly => None,
                };
                if let Some(label) = enter_label {
                    hints.push(("enter", label));
                }
                if selected.reset_key.is_some() {
                    let reset_label =
                        if matches!(selected.action, ConfigItemAction::PickModelSlot(_)) {
                            tr(strings::ACTION_INHERIT)
                        } else {
                            tr(strings::ACTION_RESET)
                        };
                    hints.push(("ctrl+r", reset_label));
                }
            }

            let esc_label = match &surface.route {
                ConfigRoute::Hub => tr(strings::ACTION_CLOSE),
                ConfigRoute::Page(page) if surface.onboarding_entry_page == Some(*page) => {
                    tr(strings::ACTION_CLOSE)
                }
                ConfigRoute::Page(_) if is_split && surface.pane == ConfigPane::Rail => {
                    tr(strings::ACTION_CLOSE)
                }
                ConfigRoute::Page(_) => tr(strings::ACTION_BACK),
            };
            hints.push(("esc", esc_label));
            hints
        }
    }
}

fn model_effort_hints(picker: &crate::models::ModelEffortPicker) -> Vec<(&'static str, String)> {
    if picker.in_effort_stage() {
        return vec![
            ("←→", tr(strings::ACTION_CHOOSE)),
            ("enter", tr(strings::ACTION_SAVE)),
            ("ctrl+s", tr(strings::ACTION_SCOPE)),
            ("esc", tr(strings::ACTION_BACK_TO_MODELS)),
        ];
    }
    let enter_label = if picker.is_inherit_selected() {
        tr(strings::ACTION_INHERIT)
    } else if picker.highlighted_supports_reasoning() {
        tr(strings::ACTION_NEXT_EFFORT)
    } else {
        tr(strings::ACTION_SELECT)
    };
    vec![
        ("↑↓", tr(strings::ACTION_MOVE)),
        ("enter", enter_label),
        ("ctrl+s", tr(strings::ACTION_SCOPE)),
        ("esc", tr(strings::ACTION_BACK)),
    ]
}

fn extension_drawer_hints(
    drawer: &crate::config::extension_drawer::ExtensionDrawerState,
) -> Vec<(&'static str, String)> {
    if drawer.is_editing_text() {
        vec![
            ("←→", tr(strings::ACTION_MOVE)),
            ("enter", tr(strings::ACTION_SELECT)),
            ("esc", tr(strings::ACTION_CANCEL)),
        ]
    } else if drawer.server_form_is_open() {
        let edit_hint = if drawer.server_form_steps_transport() {
            ("←→", tr(strings::ACTION_CHANGE))
        } else {
            ("enter", tr(strings::ACTION_EDIT))
        };
        vec![
            ("↑↓", tr(strings::ACTION_MOVE)),
            edit_hint,
            ("ctrl+s", tr(strings::ACTION_SCOPE)),
            ("esc", tr(strings::ACTION_BACK)),
        ]
    } else if drawer.focused_server_is_removed() {
        vec![
            ("↑↓", tr(strings::ACTION_MOVE)),
            ("ctrl+r", tr(strings::ACTION_RESTORE)),
            ("esc", tr(strings::EXT_ACTION_DONE)),
        ]
    } else if drawer.focused_server().is_some() {
        let mut hints = vec![
            ("↑↓", tr(strings::ACTION_MOVE)),
            ("space", tr(strings::ACTION_TOGGLE)),
            ("enter", tr(strings::ACTION_EDIT)),
            ("ctrl+r", tr(strings::ACTION_REMOVE)),
            ("esc", tr(strings::EXT_ACTION_DONE)),
        ];
        hints.retain(|(key, _)| *key != "ctrl+r" || drawer.focused_server_can_be_removed());
        hints
    } else {
        vec![
            ("↑↓", tr(strings::ACTION_MOVE)),
            ("←→", tr(strings::ACTION_PANE_VALUE)),
            ("enter", tr(strings::ACTION_EDIT)),
            ("ctrl+s", tr(strings::ACTION_SCOPE)),
            ("esc", tr(strings::EXT_ACTION_DONE)),
        ]
    }
}
