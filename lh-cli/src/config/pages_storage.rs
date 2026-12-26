use super::{
    extension_view::ConfigSnapshot,
    model::{ConfigItem, ConfigItemAction, ValueTone},
    number_settings::NumberSetting,
    pages_core::{setting_item, text_item},
    strings,
};
use crate::ui::tr;

const LIMITS: [(&str, &str); 3] = [
    (
        "storage.max_sessions_per_project",
        strings::LABEL_MAX_SESSIONS,
    ),
    ("storage.max_session_age_days", strings::LABEL_MAX_AGE),
    ("storage.max_project_bytes", strings::LABEL_MAX_PROJECT_SIZE),
];

const DEBUG_LOG: [(&str, &str); 2] = [
    ("debug_log.max_bytes", strings::LABEL_DEBUG_FILE_SIZE),
    ("debug_log.max_files", strings::LABEL_DEBUG_OLD_FILES),
];

pub(super) fn build_storage_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let limits = LIMITS
        .iter()
        .map(|(key, label)| limit_item(snapshot, key, &tr(label)));
    let debug_log = DEBUG_LOG
        .iter()
        .map(|(key, label)| number_item(snapshot, key, &tr(label)));
    let unused: Vec<ConfigItem> = snapshot
        .keys
        .iter()
        .filter_map(|row| {
            if row.is_unknown {
                Some(
                    setting_item(snapshot, &row.name, &row.name, ConfigItemAction::SelectOnly)
                        .with_note(tr(strings::NOTE_UNKNOWN_SETTING)),
                )
            } else if row.name.starts_with("ext.") && !is_declared(snapshot, &row.name) {
                Some(text_item(
                    snapshot,
                    &row.name,
                    &row.name,
                    &tr(strings::NOTE_UNUSED_SETTING),
                ))
            } else {
                None
            }
        })
        .collect();
    let unused_heading =
        (!unused.is_empty()).then(|| ConfigItem::heading(tr(strings::SECTION_UNUSED_SETTINGS)));
    [ConfigItem::heading(tr(strings::SECTION_KEPT_PER_PROJECT))]
        .into_iter()
        .chain(limits)
        .chain([ConfigItem::heading(tr(strings::SECTION_DEBUG_LOG))])
        .chain(debug_log)
        .chain(unused_heading)
        .chain(unused)
        .collect()
}

fn limit_item(snapshot: &ConfigSnapshot, key: &str, label: &str) -> ConfigItem {
    let item = number_item(snapshot, key, label).with_note(tr(strings::NOTE_STORAGE_LIMIT));
    if item.reset_key.is_some() {
        item
    } else {
        item.with_value(tr(strings::STATE_KEEP), ValueTone::Muted)
    }
}

pub(super) fn number_item(snapshot: &ConfigSnapshot, key: &str, label: &str) -> ConfigItem {
    let action = ConfigItemAction::EditText {
        key: key.to_owned(),
    };
    let item = setting_item(snapshot, key, label, action);
    let value = NumberSetting::of(key)
        .map_or_else(|| item.value.clone(), |setting| setting.shown(&item.value));
    ConfigItem { value, ..item }
}

fn is_declared(snapshot: &ConfigSnapshot, full_key: &str) -> bool {
    snapshot.extensions.iter().any(|ext| {
        ext.config_keys.iter().any(|decl| {
            lh_core::api::extensions::extension_config_key_name(&ext.name, &decl.name) == full_key
        })
    })
}
