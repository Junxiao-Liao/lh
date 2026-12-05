use lh_core::{ThinkingValue, WriteScope, infer_thinking, select_level};

use super::{
    extension_view::ConfigSnapshot,
    model::{ConfigItem, ConfigItemAction, ConfigPageGroup, ConfigPageId, KeyRow},
    pages_automation::{
        build_dynamic_workflows_page, build_research_page, build_subagents_page,
    },
    pages_workspace::{
        build_appearance_page, build_diagnostics_page, build_extensions_index,
    },
};
use crate::{
    models::{ModelSlot, format_effort, resolve_slot, short_model_name},
    ui::{glyphs, tr, tr_replace},
};

pub fn build_hub_items(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let mut items = Vec::new();
    for &group in ConfigPageGroup::ALL {
        items.push(section_header(&group.title()));
        for &page in ConfigPageId::ALL {
            if page.group() != group {
                continue;
            }
            let value = hub_badge(page, snapshot);
            items.push(ConfigItem {
                label: page.title(),
                value,
                source: None,
                inherited: false,
                prefix: None,
                meta: None,
                warning: false,
                description: page.summary(),
                reset_key: None,
                action: ConfigItemAction::OpenPage(page),
                space_action: None,
            });
        }
    }
    items
}

pub fn build_page_items(page: ConfigPageId, snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    match page {
        ConfigPageId::Models => build_models_page(snapshot),
        ConfigPageId::Approvals => build_approvals_page(snapshot),
        ConfigPageId::Editing => build_editing_page(snapshot),
        ConfigPageId::Subagents => build_subagents_page(snapshot),
        ConfigPageId::DynamicWorkflows => build_dynamic_workflows_page(snapshot),
        ConfigPageId::Research => build_research_page(snapshot),
        ConfigPageId::Extensions => build_extensions_index(snapshot),
        ConfigPageId::Appearance => build_appearance_page(snapshot),
        ConfigPageId::Diagnostics => build_diagnostics_page(snapshot),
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
    let mut items = vec![section_header(&tr(super::strings::SECTION_MODEL_CASCADE))];
    for &slot in &visible_slots {
        let resolved = resolve_slot(slot, &snapshot.keys);
        let value = match &resolved.model {
            Some(model_ref) => {
                let short = short_model_name(model_ref);
                let effort = resolved_effort_label(snapshot, model_ref, resolved.effort);
                let pad_col: usize = if resolved.inherited { 18 } else { 20 };
                let clipped = clip_chars(&short, pad_col.saturating_sub(1));
                format!("{clipped:<pad_col$} {effort}")
            }
            None => tr(super::strings::STATE_UNSET),
        };
        let meta = if resolved.inherited {
            Some(tr(super::strings::STATE_INHERITED))
        } else {
            resolved.source.map(|s| s.as_str().to_owned())
        };
        let reset_key = if slot != ModelSlot::Primary && !resolved.inherited {
            Some(slot.model_key().to_owned())
        } else {
            None
        };
        items.push(ConfigItem {
            label: slot.label().to_owned(),
            value,
            source: resolved.source,
            inherited: resolved.inherited,
            prefix: Some(slot.tree_prefix(&visible_slots)),
            meta,
            warning: false,
            description: slot.description().to_owned(),
            reset_key,
            action: ConfigItemAction::PickModelSlot(slot),
            space_action: None,
        });
    }

    items.push(section_header(&tr(super::strings::SECTION_WIRE_PROTOCOL)));
    let mut global_protocol = choice_item(
        snapshot,
        "protocol",
        &tr(super::strings::LABEL_GLOBAL_PROTOCOL),
        &tr(super::strings::DESC_GLOBAL_PROTOCOL),
    );
    if value_of(snapshot, "protocol").trim().is_empty() {
        global_protocol.value = tr(super::strings::STATE_AUTO);
    }
    items.push(global_protocol);
    for entry in &snapshot.model_protocols {
        items.push(ConfigItem {
            label: entry.model_ref.clone(),
            value: entry.protocol.as_str().to_owned(),
            source: Some(entry.scope),
            inherited: false,
            prefix: None,
            meta: Some(entry.scope.as_str().to_owned()),
            warning: false,
            description: tr(super::strings::DESC_MODEL_PROTOCOL_OVERRIDE),
            reset_key: Some(entry.model_ref.clone()),
            action: ConfigItemAction::PickModelProtocol {
                model_ref: entry.model_ref.clone(),
                current: entry.protocol,
            },
            space_action: None,
        });
    }
    items.push(ConfigItem {
        label: tr(super::strings::LABEL_ADD_MODEL_PROTOCOL),
        value: String::new(),
        source: None,
        inherited: false,
        prefix: None,
        meta: None,
        warning: false,
        description: tr(super::strings::DESC_ADD_MODEL_PROTOCOL),
        reset_key: None,
        action: ConfigItemAction::AddModelProtocolOverride,
        space_action: None,
    });
    items
}

fn build_editing_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let mode = value_of(snapshot, "edit.mode");
    let desc = if mode == "lazy" {
        tr(super::strings::DESC_EDITING_LAZY)
    } else {
        tr(super::strings::DESC_EDITING_DEFAULT)
    };
    let mut items = vec![
        section_header(&tr(super::strings::SECTION_EDITING_MODE)),
        choice_item(
            snapshot,
            "edit.mode",
            &tr(super::strings::LABEL_EDITING_MODE),
            &desc,
        ),
    ];
    if mode == "lazy" {
        let resolved = resolve_slot(ModelSlot::EditApply, &snapshot.keys);
        let value = match &resolved.model {
            Some(model_ref) => format!(
                "{} {}",
                short_model_name(model_ref),
                resolved_effort_label(snapshot, model_ref, resolved.effort)
            ),
            None => tr(super::strings::STATE_UNSET),
        };
        items.push(ConfigItem {
            label: tr(super::strings::LABEL_EDIT_APPLY),
            value,
            source: resolved.source,
            inherited: resolved.inherited,
            prefix: None,
            meta: None,
            warning: false,
            description: ModelSlot::EditApply.description().to_owned(),
            reset_key: None,
            action: ConfigItemAction::PickModelSlot(ModelSlot::EditApply),
            space_action: None,
        });
    }
    items
}

fn build_approvals_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let mode = value_of(snapshot, "approval.mode");
    let is_yolo = mode == "yolo";
    let mode_desc = if is_yolo {
        tr(super::strings::DESC_APPROVAL_YOLO)
    } else {
        tr(super::strings::DESC_APPROVAL_DEFAULT)
    };
    let mut mode_item = choice_item(
        snapshot,
        "approval.mode",
        &tr(super::strings::LABEL_PERMISSION_MODE),
        &mode_desc,
    );
    mode_item.warning = is_yolo;

    let mut items = vec![
        section_header(&tr(super::strings::SECTION_POLICY)),
        mode_item,
        section_header(&tr(super::strings::SECTION_SAVED_GRANTS)),
    ];
    if snapshot.grants.is_empty() {
        items.push(info_item(
            &tr(super::strings::LABEL_SAVED_GRANTS),
            &tr(super::strings::STATE_NONE),
            &tr(super::strings::DESC_NO_GRANTS),
        ));
    } else {
        for grant in &snapshot.grants {
            let scope = super::grants::scope_label(grant.scope);
            items.push(ConfigItem {
                label: tr_replace(
                    super::strings::FORMAT_REVOKE_GRANT,
                    &[("{scope}", scope), ("{label}", &grant.label)],
                ),
                value: tr(super::strings::STATE_REVOKE),
                source: None,
                inherited: false,
                prefix: None,
                meta: Some(scope.to_owned()),
                warning: false,
                description: tr(super::strings::DESC_REVOKE_GRANT),
                reset_key: None,
                action: ConfigItemAction::RevokeGrant(grant.clone()),
                space_action: None,
            });
        }
    }
    items
}

fn hub_badge(page: ConfigPageId, snapshot: &ConfigSnapshot) -> String {
    match page {
        ConfigPageId::Models => {
            let model = value_of(snapshot, "model");
            if model.is_empty() {
                tr(super::strings::STATE_UNSET)
            } else {
                short_model_name(&model)
            }
        }
        ConfigPageId::Editing => {
            let mode = value_of(snapshot, "edit.mode");
            if mode.is_empty() {
                "exact".to_owned()
            } else {
                mode
            }
        }
        ConfigPageId::Approvals => {
            let mode = value_of(snapshot, "approval.mode");
            let grants = snapshot.grants.len();
            if grants == 0 {
                mode
            } else {
                let count_s = grants.to_string();
                tr_replace(
                    super::strings::FORMAT_GRANTS,
                    &[("{mode}", &mode), ("{count}", &count_s)],
                )
            }
        }
        ConfigPageId::Appearance => {
            let theme = value_of(snapshot, "theme");
            let alerts = if value_of(snapshot, "notifications.enabled") == "true" {
                tr(super::strings::STATE_ALERTS_ON)
            } else {
                tr(super::strings::STATE_ALERTS_OFF)
            };
            tr_replace(
                super::strings::FORMAT_THEME_ALERTS,
                &[("{theme}", &theme), ("{alerts}", &alerts)],
            )
        }
        ConfigPageId::Subagents => {
            let runner_raw = value_of(snapshot, "subagents.backend");
            if runner_raw.is_empty() || runner_raw == "lh" {
                tr(super::strings::STATE_BUILTIN)
            } else {
                runner_raw
            }
        }
        ConfigPageId::DynamicWorkflows => {
            let count = snapshot.workflows.len().to_string();
            tr_replace(super::strings::FORMAT_SCRIPTS, &[("{count}", &count)])
        }
        ConfigPageId::Research => {
            let depth = value_of(snapshot, "research.default_depth");
            let tools = (snapshot.search_tools.len() + snapshot.fetch_tools.len()).to_string();
            tr_replace(
                super::strings::FORMAT_WEB_TOOLS,
                &[("{depth}", &depth), ("{count}", &tools)],
            )
        }
        ConfigPageId::Extensions => {
            let count = snapshot.extensions.len().to_string();
            tr_replace(super::strings::FORMAT_INSTALLED, &[("{count}", &count)])
        }
        ConfigPageId::Diagnostics => tr(super::strings::STATE_DEBUG_RAW),
    }
}

fn resolved_effort_label(snapshot: &ConfigSnapshot, model_ref: &str, effort: f64) -> String {
    let levels = snapshot
        .model_levels
        .get(model_ref)
        .cloned()
        .unwrap_or_else(|| infer_thinking(model_ref, None).0);
    if !levels.is_empty()
        && let Some(thinking) = ThinkingValue::new(effort)
    {
        if thinking.is_off() {
            return tr(super::strings::STATE_OFF);
        }
        if let Some(index) = select_level(thinking, &levels)
            && let Some(level) = levels.get(index)
        {
            return level.clone();
        }
    }
    format_effort(effort)
}

fn clip_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 || text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut clipped: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    clipped.push('…');
    clipped
}

pub(super) fn find_row<'a>(snapshot: &'a ConfigSnapshot, key: &str) -> Option<&'a KeyRow> {
    snapshot.keys.iter().find(|row| row.name == key)
}

pub(super) fn value_of(snapshot: &ConfigSnapshot, key: &str) -> String {
    find_row(snapshot, key)
        .map(|row| row.value.clone())
        .unwrap_or_default()
}

pub(super) fn source_of(snapshot: &ConfigSnapshot, key: &str) -> Option<WriteScope> {
    find_row(snapshot, key).and_then(|row| row.source)
}

fn display_or_unset(value: String) -> String {
    if value.trim().is_empty() {
        tr(super::strings::STATE_UNSET)
    } else {
        value
    }
}

pub(super) fn section_header(title: &str) -> ConfigItem {
    ConfigItem {
        label: title.to_owned(),
        value: String::new(),
        source: None,
        inherited: false,
        prefix: None,
        meta: None,
        warning: false,
        description: String::new(),
        reset_key: None,
        action: ConfigItemAction::SectionHeader,
        space_action: None,
    }
}

pub(super) fn bool_item(
    snapshot: &ConfigSnapshot,
    key: &str,
    label: &str,
    description: &str,
) -> ConfigItem {
    let raw = value_of(snapshot, key);
    let current = matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "true" | "1" | "yes" | "on"
    );
    let source = source_of(snapshot, key);
    ConfigItem {
        label: label.to_owned(),
        value: if current {
            format!("{}  {}", glyphs::ON, tr(super::strings::STATE_ON))
        } else {
            format!("{}  {}", glyphs::OFF, tr(super::strings::STATE_OFF))
        },
        source,
        inherited: false,
        prefix: None,
        meta: source.map(|s| s.as_str().to_owned()),
        warning: false,
        description: description.to_owned(),
        reset_key: Some(key.to_owned()),
        action: ConfigItemAction::ToggleBool {
            key: key.to_owned(),
            current,
        },
        space_action: None,
    }
}

pub(super) fn choice_item(
    snapshot: &ConfigSnapshot,
    key: &str,
    label: &str,
    description: &str,
) -> ConfigItem {
    let options = find_row(snapshot, key)
        .and_then(|row| row.options.clone())
        .unwrap_or_default();
    choice_item_with_options(snapshot, key, label, description, options)
}

pub(super) fn choice_item_with_options(
    snapshot: &ConfigSnapshot,
    key: &str,
    label: &str,
    description: &str,
    options: Vec<String>,
) -> ConfigItem {
    let source = source_of(snapshot, key);
    ConfigItem {
        label: label.to_owned(),
        value: display_or_unset(value_of(snapshot, key)),
        source,
        inherited: false,
        prefix: None,
        meta: source.map(|s| s.as_str().to_owned()),
        warning: false,
        description: description.to_owned(),
        reset_key: Some(key.to_owned()),
        action: ConfigItemAction::PickChoice {
            key: key.to_owned(),
            label: label.to_owned(),
            options,
        },
        space_action: None,
    }
}

pub(super) fn text_item(
    snapshot: &ConfigSnapshot,
    key: &str,
    label: &str,
    description: &str,
) -> ConfigItem {
    let source = source_of(snapshot, key);
    ConfigItem {
        label: label.to_owned(),
        value: display_or_unset(value_of(snapshot, key)),
        source,
        inherited: false,
        prefix: None,
        meta: source.map(|s| s.as_str().to_owned()),
        warning: false,
        description: description.to_owned(),
        reset_key: Some(key.to_owned()),
        action: ConfigItemAction::EditText {
            key: key.to_owned(),
            label: label.to_owned(),
        },
        space_action: None,
    }
}

pub(super) fn info_item(label: &str, value: &str, description: &str) -> ConfigItem {
    ConfigItem {
        label: label.to_owned(),
        value: value.to_owned(),
        source: None,
        inherited: false,
        prefix: None,
        meta: None,
        warning: false,
        description: description.to_owned(),
        reset_key: None,
        action: ConfigItemAction::InfoOnly,
        space_action: None,
    }
}

pub(super) fn parse_csv(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(str::to_owned)
        .collect()
}
