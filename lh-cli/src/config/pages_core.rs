use lh_core::api::config::WriteScope;
use lh_core::api::models::{ThinkingValue, infer_thinking, select_level};

use super::{
    choice_values::value_meaning,
    extension_view::ConfigSnapshot,
    grants::scope_label,
    model::{ConfigItem, ConfigItemAction, ConfigPageId, KeyRow, ValueTone},
    pages_automation::build_deep_research_page,
    pages_extensions::build_extensions_page,
    pages_storage::build_storage_page,
    strings,
};
use crate::{
    models::{ModelSlot, effort_label, resolve_slot, short_model_name},
    ui::{glyphs, tr, tr_replace},
};

pub(super) fn build_hub_items(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    ConfigPageId::ALL
        .iter()
        .map(|page| {
            ConfigItem::new(page.title(), ConfigItemAction::SelectOnly)
                .with_value(page_summary(*page, snapshot), ValueTone::Muted)
        })
        .collect()
}

pub(super) fn build_page_items(page: ConfigPageId, snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    match page {
        ConfigPageId::Models => build_models_page(snapshot),
        ConfigPageId::Approvals => build_approvals_page(snapshot),
        ConfigPageId::Editing => build_editing_page(snapshot),
        ConfigPageId::DeepResearch => build_deep_research_page(snapshot),
        ConfigPageId::Extensions => build_extensions_page(snapshot),
        ConfigPageId::Appearance => {
            vec![choice_item(
                snapshot,
                "theme",
                &tr(strings::LABEL_COLOR_THEME),
                "",
            )]
        }
        ConfigPageId::Storage => build_storage_page(snapshot),
    }
}

fn page_summary(page: ConfigPageId, snapshot: &ConfigSnapshot) -> String {
    match page {
        ConfigPageId::Models => {
            let model = value_of(snapshot, "model");
            if model.is_empty() {
                tr(strings::STATE_UNSET)
            } else {
                short_model_name(&model)
            }
        }
        ConfigPageId::Approvals => value_of(snapshot, "approval.mode"),
        ConfigPageId::Editing => value_of(snapshot, "edit.mode"),
        ConfigPageId::DeepResearch => value_of(snapshot, "deep_research.default_depth"),
        ConfigPageId::Extensions => tr_replace(
            strings::FORMAT_INSTALLED,
            &[("{count}", &snapshot.extensions.len().to_string())],
        ),
        ConfigPageId::Appearance => value_of(snapshot, "theme"),
        ConfigPageId::Storage => String::new(),
    }
}

fn build_models_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let visible_slots: Vec<ModelSlot> = ModelSlot::ALL
        .iter()
        .copied()
        .filter(|slot| match slot {
            ModelSlot::EditApply => value_of(snapshot, "edit.mode") == "lazy",
            ModelSlot::SubagentsGeneral => {
                value_of(snapshot, "subagents.general.enabled") != "false"
            }
            ModelSlot::Reviewer => value_of(snapshot, "approval.mode") != "yolo",
            _ => true,
        })
        .collect();
    let slots = visible_slots.iter().map(|slot| ConfigItem {
        prefix: slot.tree_prefix(&visible_slots),
        ..model_slot_item(snapshot, *slot)
    });
    let mut every_model = choice_item(snapshot, "protocol", &tr(strings::LABEL_ALL_MODELS), "");
    if value_of(snapshot, "protocol").trim().is_empty() {
        every_model.value = tr(strings::STATE_AUTO);
    }
    let overrides = snapshot.model_protocols.iter().map(|entry| ConfigItem {
        reset_key: Some(entry.model_ref.clone()),
        ..ConfigItem::new(
            entry.model_ref.clone(),
            ConfigItemAction::PickModelProtocol {
                model_ref: entry.model_ref.clone(),
                current: entry.protocol,
            },
        )
        .with_value(entry.protocol.as_str(), ValueTone::Plain)
        .saved_in(Some(entry.scope))
    });
    slots
        .chain([
            ConfigItem::heading(tr(strings::SECTION_API_FORMAT)),
            every_model,
        ])
        .chain(overrides)
        .chain([ConfigItem::new(
            tr(strings::LABEL_ADD_API_FORMAT),
            ConfigItemAction::AddModelProtocolOverride,
        )])
        .collect()
}

fn model_slot_item(snapshot: &ConfigSnapshot, slot: ModelSlot) -> ConfigItem {
    let resolved = resolve_slot(slot, &snapshot.keys);
    let value = resolved.model.as_ref().map_or_else(
        || tr(strings::STATE_UNSET),
        |model| {
            std::iter::once(model.clone())
                .chain(effort_name(snapshot, model, resolved.effort))
                .collect::<Vec<_>>()
                .join(" · ")
        },
    );
    let tone = if resolved.inherited || resolved.model.is_none() {
        ValueTone::Muted
    } else {
        ValueTone::Plain
    };
    let item = ConfigItem::new(slot.label(), ConfigItemAction::PickModelSlot(slot))
        .with_value(value, tone)
        .with_note(slot.description());
    if resolved.inherited {
        return ConfigItem {
            meta: tr(strings::STATE_INHERITED),
            ..item
        };
    }
    ConfigItem {
        reset_key: (slot != ModelSlot::Primary).then(|| slot.model_key().to_owned()),
        ..item.saved_in(resolved.source)
    }
}

fn build_editing_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let mode = choice_item(snapshot, "edit.mode", &tr(strings::LABEL_EDITING_MODE), "");
    let apply_model = (value_of(snapshot, "edit.mode") == "lazy")
        .then(|| model_slot_item(snapshot, ModelSlot::EditApply));
    std::iter::once(mode).chain(apply_model).collect()
}

fn build_approvals_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let sandbox = snapshot
        .sandbox_range
        .as_ref()
        .filter(|range| !range.is_empty())
        .map_or_default(|range| {
            tr_replace(strings::NOTE_SANDBOX, &[("{details}", &range.join("; "))])
        });
    let mut mode = choice_item(
        snapshot,
        "approval.mode",
        &tr(strings::LABEL_PERMISSION_MODE),
        &sandbox,
    );
    if value_of(snapshot, "approval.mode") == "yolo" {
        mode.tone = ValueTone::Warning;
    }
    let heading = tr(strings::SECTION_SAVED_PERMISSIONS);
    if snapshot.grants.is_empty() {
        let none = info_item(&heading, &tr(strings::STATE_NONE), "");
        return vec![mode, none];
    }
    let grants = snapshot.grants.iter().map(|grant| ConfigItem {
        meta: scope_label(grant.scope).to_owned(),
        ..ConfigItem::new(
            grant.label.clone(),
            ConfigItemAction::RevokeGrant(grant.clone()),
        )
    });
    [mode, ConfigItem::heading(heading)]
        .into_iter()
        .chain(grants)
        .collect()
}

fn effort_name(snapshot: &ConfigSnapshot, model_ref: &str, effort: f64) -> Option<String> {
    let thinking = ThinkingValue::new(effort)?;
    let levels = snapshot
        .model_levels
        .get(model_ref)
        .cloned()
        .unwrap_or_else(|| infer_thinking(model_ref, None).0);
    if levels.is_empty() {
        return (!thinking.is_off()).then(|| effort_label(effort).to_owned());
    }
    if thinking.is_off() {
        return Some(tr(strings::STATE_OFF));
    }
    select_level(thinking, &levels).and_then(|index| levels.get(index).cloned())
}

fn find_row<'a>(snapshot: &'a ConfigSnapshot, key: &str) -> Option<&'a KeyRow> {
    snapshot.keys.iter().find(|row| row.name == key)
}

pub(super) fn value_of(snapshot: &ConfigSnapshot, key: &str) -> String {
    find_row(snapshot, key).map_or_default(|row| row.value.clone())
}

pub(super) fn source_of(snapshot: &ConfigSnapshot, key: &str) -> Option<WriteScope> {
    find_row(snapshot, key).and_then(|row| row.source)
}

pub(super) fn on_off(is_on: bool) -> (String, ValueTone) {
    if is_on {
        (
            format!("{} {}", glyphs::ON, tr(strings::STATE_ON)),
            ValueTone::On,
        )
    } else {
        (
            format!("{} {}", glyphs::OFF, tr(strings::STATE_OFF)),
            ValueTone::Muted,
        )
    }
}

pub(super) fn setting_item(
    snapshot: &ConfigSnapshot,
    key: &str,
    label: &str,
    action: ConfigItemAction,
) -> ConfigItem {
    let source = source_of(snapshot, key);
    let value = value_of(snapshot, key);
    let (value, tone) = if value.trim().is_empty() {
        (tr(strings::STATE_UNSET), ValueTone::Muted)
    } else {
        (value, ValueTone::Plain)
    };
    ConfigItem {
        reset_key: source.map(|_| key.to_owned()),
        ..ConfigItem::new(label, action)
            .with_value(value, tone)
            .saved_in(source)
    }
}

pub(super) fn bool_item(
    snapshot: &ConfigSnapshot,
    key: &str,
    label: &str,
    note: &str,
) -> ConfigItem {
    let current = matches!(
        value_of(snapshot, key).trim().to_ascii_lowercase().as_str(),
        "true" | "1" | "yes" | "on"
    );
    let (value, tone) = on_off(current);
    let action = ConfigItemAction::ToggleBool {
        key: key.to_owned(),
        current,
    };
    setting_item(snapshot, key, label, action)
        .with_value(value, tone)
        .with_note(note)
}

pub(super) fn choice_item(
    snapshot: &ConfigSnapshot,
    key: &str,
    label: &str,
    note: &str,
) -> ConfigItem {
    let options = find_row(snapshot, key)
        .and_then(|row| row.options.clone())
        .unwrap_or_default();
    let meaning = value_meaning(key, &value_of(snapshot, key));
    let action = ConfigItemAction::PickChoice {
        key: key.to_owned(),
        options,
    };
    setting_item(snapshot, key, label, action)
        .with_note(format!("{meaning}\n{note}").trim().to_owned())
}

pub(super) fn text_item(
    snapshot: &ConfigSnapshot,
    key: &str,
    label: &str,
    note: &str,
) -> ConfigItem {
    let action = ConfigItemAction::EditText {
        key: key.to_owned(),
    };
    setting_item(snapshot, key, label, action).with_note(note)
}

pub(super) fn info_item(label: &str, value: &str, note: &str) -> ConfigItem {
    ConfigItem::new(label, ConfigItemAction::InfoOnly)
        .with_value(value, ValueTone::Muted)
        .with_note(note)
}
