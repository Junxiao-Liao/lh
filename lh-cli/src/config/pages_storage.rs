use super::{
    extension_view::ConfigSnapshot,
    model::{ConfigItem, ConfigItemAction},
    number_settings::NumberSetting,
    pages_core::{setting_item, text_item},
    strings,
};
use crate::ui::tr;

const LIMITS: [(&str, &str); 4] = [
    (
        "storage.max_sessions_per_project",
        strings::LABEL_MAX_SESSIONS,
    ),
    (
        "storage.max_deep_research_runs_per_project",
        strings::LABEL_MAX_RESEARCH_RUNS,
    ),
    ("storage.max_session_age_days", strings::LABEL_MAX_AGE),
    ("storage.max_project_bytes", strings::LABEL_MAX_PROJECT_SIZE),
];

const DEBUG_LOG: [(&str, &str); 2] = [
    ("debug_log.max_bytes", strings::LABEL_DEBUG_FILE_SIZE),
    ("debug_log.max_files", strings::LABEL_DEBUG_OLD_FILES),
];

pub(super) fn build_storage_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let rows = |settings: &[(&str, &str)], note: &str| -> Vec<ConfigItem> {
        settings
            .iter()
            .map(|(key, label)| number_item(snapshot, key, &tr(label)).with_note(note))
            .collect()
    };
    let unused: Vec<ConfigItem> = snapshot
        .keys
        .iter()
        .filter(|row| row.name.starts_with("ext.") && !is_declared(snapshot, &row.name))
        .map(|row| {
            text_item(
                snapshot,
                &row.name,
                &row.name,
                &tr(strings::NOTE_UNUSED_SETTING),
            )
        })
        .collect();
    let unused_heading =
        (!unused.is_empty()).then(|| ConfigItem::heading(tr(strings::SECTION_UNUSED_SETTINGS)));
    [ConfigItem::heading(tr(strings::SECTION_KEPT_PER_PROJECT))]
        .into_iter()
        .chain(rows(&LIMITS, &tr(strings::NOTE_STORAGE_LIMIT)))
        .chain([ConfigItem::heading(tr(strings::SECTION_DEBUG_LOG))])
        .chain(rows(&DEBUG_LOG, ""))
        .chain(unused_heading)
        .chain(unused)
        .collect()
}

fn number_item(snapshot: &ConfigSnapshot, key: &str, label: &str) -> ConfigItem {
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
