use super::{
    extension_view::{ConfigSnapshot, ExtensionSummary},
    model::{ConfigItem, ConfigItemAction},
    pages_automation::acp_toggle_description,
    pages_core::{bool_item, choice_item, info_item, section_header, source_of, text_item},
};
use crate::ui::{glyphs, tr, tr_replace};

pub(super) fn build_appearance_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    vec![
        section_header(&tr(super::strings::SECTION_THEME)),
        choice_item(
            snapshot,
            "theme",
            &tr(super::strings::LABEL_COLOR_THEME),
            &tr(super::strings::DESC_THEME),
        ),
        section_header(&tr(super::strings::SECTION_TERMINAL)),
        bool_item(
            snapshot,
            "notifications.enabled",
            &tr(super::strings::LABEL_UNFOCUSED_ALERTS),
            &tr(super::strings::DESC_NOTIFICATIONS),
        ),
        text_item(
            snapshot,
            "keymap.overrides",
            &tr(super::strings::LABEL_KEYMAP_OVERRIDES),
            &tr(super::strings::DESC_KEYMAP),
        ),
    ]
}

pub(super) fn build_extensions_index(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let mut items = vec![
        action_item(
            &tr(super::strings::LABEL_ADD_EXTENSION),
            &tr(super::strings::DESC_ADD_EXTENSION),
            ConfigItemAction::AddExtension,
        ),
        action_item(
            &tr(super::strings::LABEL_RELOAD_EXTENSIONS),
            &tr(super::strings::DESC_RELOAD_EXTENSIONS),
            ConfigItemAction::ReloadExtensions,
        ),
    ];
    if snapshot.extensions.is_empty() {
        items.push(info_item(
            &tr(super::strings::LABEL_NO_EXTENSIONS),
            "",
            &tr(super::strings::DESC_NO_EXTENSIONS),
        ));
        return items;
    }

    let providers: Vec<&ExtensionSummary> = snapshot
        .extensions
        .iter()
        .filter(|ext| ext.provider_id.is_some())
        .collect();
    let tools: Vec<&ExtensionSummary> = snapshot
        .extensions
        .iter()
        .filter(|ext| ext.provider_id.is_none() && ext.acp_agent.is_none() && !ext.tools.is_empty())
        .collect();
    let acp: Vec<&ExtensionSummary> = snapshot
        .extensions
        .iter()
        .filter(|ext| ext.acp_agent.is_some())
        .collect();
    let other: Vec<&ExtensionSummary> = snapshot
        .extensions
        .iter()
        .filter(|ext| ext.provider_id.is_none() && ext.acp_agent.is_none() && ext.tools.is_empty())
        .collect();

    if !providers.is_empty() {
        items.push(section_header(&tr(super::strings::SECTION_PROVIDERS)));
        for ext in providers {
            items.push(extension_row(ext));
        }
    }
    if !tools.is_empty() {
        items.push(section_header(&tr(super::strings::SECTION_TOOLS)));
        for ext in tools {
            items.push(extension_row(ext));
        }
    }
    if !acp.is_empty() {
        items.push(section_header(&tr(super::strings::SECTION_ACP_AGENTS)));
        for ext in acp {
            items.push(acp_extension_row(ext, snapshot));
        }
    }
    if !other.is_empty() {
        items.push(section_header(&tr(super::strings::SECTION_OTHER)));
        for ext in other {
            items.push(extension_row(ext));
        }
    }
    items
}

pub fn build_extension_items(
    ext: &ExtensionSummary,
    snapshot: &ConfigSnapshot,
) -> Vec<ConfigItem> {
    let mut items = vec![section_header(&tr(super::strings::SECTION_DETAILS))];
    let desc = ext
        .description
        .clone()
        .unwrap_or_else(|| tr(super::strings::DEFAULT_EXTENSION_DESCRIPTION));
    items.push(info_item(
        &tr(super::strings::LABEL_OVERVIEW),
        &tr_replace(
            super::strings::FORMAT_VERSION_SOURCE,
            &[("{version}", &ext.version), ("{source}", &ext.source_label)],
        ),
        &tr_replace(
            super::strings::FORMAT_EXTENSION_LOCATION,
            &[("{description}", &desc), ("{directory}", &ext.directory)],
        ),
    ));

    if let Some(acp) = &ext.acp_agent {
        let (binary_val, binary_desc, warn) = match &acp.found_path {
            Some(path) => (
                tr_replace(super::strings::FORMAT_FOUND, &[("{path}", path)]),
                tr_replace(
                    super::strings::FORMAT_BINARY_FOUND,
                    &[("{command}", &acp.command), ("{path}", path)],
                ),
                false,
            ),
            None => {
                let hint = acp
                    .install_hint
                    .clone()
                    .unwrap_or_else(|| tr(super::strings::INSTALL_AGENT_BINARY));
                (
                    tr(super::strings::STATE_NOT_FOUND_ALERT),
                    tr_replace(
                        super::strings::FORMAT_BINARY_MISSING,
                        &[("{command}", &acp.command), ("{hint}", &hint)],
                    ),
                    true,
                )
            }
        };
        let mut binary_item = info_item(&tr(super::strings::LABEL_BINARY), &binary_val, &binary_desc);
        binary_item.warning = warn;
        items.push(binary_item);
    }

    if let Some(provider_id) = &ext.provider_id {
        let fmt = ext.provider_format.as_deref().unwrap_or("unknown");
        let url = ext.provider_base_url.as_deref().unwrap_or("");
        items.push(info_item(
            &tr(super::strings::LABEL_PROVIDER),
            &format!("{provider_id} ({fmt})"),
            &tr_replace(super::strings::FORMAT_PROVIDER_BASE, &[("{url}", url)]),
        ));
    }
    if !ext.tools.is_empty() {
        let names = ext
            .tools
            .iter()
            .map(|tool| {
                let role = match tool.role {
                    lh_core::ToolRole::WebSearch => " [web_search]",
                    lh_core::ToolRole::WebFetch => " [web_fetch]",
                    lh_core::ToolRole::General => "",
                };
                format!("{}{role}", tool.name)
            })
            .collect::<Vec<_>>()
            .join(", ");
        items.push(info_item(
            &tr(super::strings::LABEL_REGISTERED_TOOLS),
            &names,
            &tr(super::strings::DESC_TOOLS_REGISTERED),
        ));
    }

    if !ext.secrets.is_empty() {
        items.push(section_header(&tr(super::strings::SECTION_SECRETS)));
        for secret in &ext.secrets {
            let status = if secret.configured {
                tr(super::strings::STATE_CONFIGURED)
            } else {
                tr(super::strings::STATE_MISSING)
            };
            let description = secret.description.clone().unwrap_or_else(|| {
                tr_replace(
                    super::strings::DESC_EXTENSION_SECRET,
                    &[("{env}", &secret.env_var)],
                )
            });
            let mut item = info_item(
                &tr_replace(
                    super::strings::LABEL_EXTENSION_SECRET,
                    &[("{name}", &secret.name)],
                ),
                &format!("{} · {}", secret.env_var, status),
                &description,
            );
            item.warning = !secret.configured;
            items.push(item);
        }
    }

    items.push(section_header(&tr(super::strings::SECTION_SETTINGS)));
    let mut has_settings = false;
    if let Some(acp) = &ext.acp_agent {
        has_settings = true;
        let name = &acp.name;
        let mut enabled_item = bool_item(
            snapshot,
            &format!("subagents.external.{name}.enabled"),
            "enabled",
            &acp_toggle_description(acp),
        );
        enabled_item.warning = acp.enabled && acp.found_path.is_none();
        items.push(enabled_item);
        items.push(text_item(
            snapshot,
            &format!("subagents.external.{name}.command"),
            "command",
            &tr(super::strings::DESC_ACP_COMMAND),
        ));
        items.push(text_item(
            snapshot,
            &format!("subagents.external.{name}.args"),
            "args",
            &tr(super::strings::DESC_ACP_ARGS),
        ));
        items.push(text_item(
            snapshot,
            &format!("subagents.external.{name}.env"),
            "env",
            &tr(super::strings::DESC_ACP_ENV),
        ));
        items.push(text_item(
            snapshot,
            &format!("subagents.external.{name}.description"),
            "description",
            &tr(super::strings::DESC_ACP_DESCRIPTION),
        ));
    }

    if !ext.config_keys.is_empty() {
        has_settings = true;
        for decl in &ext.config_keys {
            let full_key = lh_core::extension_config_key_name(&ext.name, &decl.name);
            let human_desc = decl
                .description
                .clone()
                .unwrap_or_else(|| format!("{} ({})", full_key, decl.value_type));
            if matches!(decl.value_type.as_str(), "bool" | "boolean") {
                items.push(bool_item(snapshot, &full_key, &decl.name, &human_desc));
            } else {
                items.push(text_item(snapshot, &full_key, &decl.name, &human_desc));
            }
        }
    }

    if !has_settings {
        items.push(info_item(
            &tr(super::strings::LABEL_SETTINGS),
            &tr(super::strings::STATE_NO_CONFIG_KEYS),
            &tr(super::strings::DESC_NO_SETTINGS),
        ));
    }
    items
}

pub(super) fn build_diagnostics_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let mut items = vec![
        section_header(&tr(super::strings::SECTION_DEBUG_LOG)),
        text_item(
            snapshot,
            "debug_log.max_bytes",
            &tr(super::strings::LABEL_MAX_BYTES),
            &tr(super::strings::DESC_DEBUG_BYTES),
        ),
        text_item(
            snapshot,
            "debug_log.max_files",
            &tr(super::strings::LABEL_MAX_FILES),
            &tr(super::strings::DESC_DEBUG_FILES),
        ),
        section_header(&tr(super::strings::SECTION_CUSTOM_KEYS)),
    ];
    for row in &snapshot.keys {
        if row.name.starts_with("ext.") && !is_declared_extension_key(snapshot, &row.name) {
            items.push(text_item(
                snapshot,
                &row.name,
                &row.name,
                &tr(super::strings::DESC_STORED_EXTENSION),
            ));
        }
    }
    items.push(ConfigItem {
        label: tr(super::strings::LABEL_ADD_CUSTOM_KEY),
        value: String::new(),
        source: None,
        inherited: false,
        prefix: None,
        meta: None,
        warning: false,
        description: tr(super::strings::DESC_CUSTOM_KEY),
        reset_key: None,
        action: ConfigItemAction::AddCustomKey,
        space_action: None,
    });
    items
}

fn is_declared_extension_key(snapshot: &ConfigSnapshot, full_key: &str) -> bool {
    snapshot.extensions.iter().any(|ext| {
        ext.config_keys
            .iter()
            .any(|decl| lh_core::extension_config_key_name(&ext.name, &decl.name) == full_key)
    })
}

fn action_item(label: &str, description: &str, action: ConfigItemAction) -> ConfigItem {
    ConfigItem {
        label: label.to_owned(),
        value: String::new(),
        source: None,
        inherited: false,
        prefix: None,
        meta: None,
        warning: false,
        description: description.to_owned(),
        reset_key: None,
        action,
        space_action: None,
    }
}

fn extension_row(ext: &ExtensionSummary) -> ConfigItem {
    let value = ext
        .description
        .as_deref()
        .unwrap_or("extension")
        .to_owned();
    ConfigItem {
        label: ext.name.clone(),
        value: value.clone(),
        source: None,
        inherited: false,
        prefix: None,
        meta: Some(ext.source_label.clone()),
        warning: false,
        description: if value.is_empty() {
            tr_replace(super::strings::DESC_OPEN_EXTENSION, &[("{name}", &ext.name)])
        } else {
            value
        },
        reset_key: None,
        action: ConfigItemAction::OpenExtension(ext.name.clone()),
        space_action: None,
    }
}

fn acp_extension_row(ext: &ExtensionSummary, snapshot: &ConfigSnapshot) -> ConfigItem {
    let Some(acp) = &ext.acp_agent else {
        return extension_row(ext);
    };
    let toggle_value = if acp.enabled {
        format!("{} {}", glyphs::ON, tr(super::strings::STATE_ON))
    } else {
        format!("{} {}", glyphs::OFF, tr(super::strings::STATE_OFF))
    };
    let binary_status = match &acp.found_path {
        Some(path) => tr_replace(super::strings::FORMAT_FOUND, &[("{path}", path)]),
        None if acp.enabled => tr(super::strings::STATE_NOT_FOUND_ALERT),
        None => tr(super::strings::STATE_NOT_FOUND),
    };
    let enabled_key = format!("subagents.external.{}.enabled", acp.name);
    let meta = source_of(snapshot, &enabled_key)
        .map(|scope| {
            tr_replace(
                super::strings::FORMAT_META_SCOPE,
                &[("{status}", &binary_status), ("{scope}", scope.as_str())],
            )
        })
        .unwrap_or(binary_status);
    let desc = if acp.enabled && acp.found_path.is_none() {
        let hint = acp
            .install_hint
            .clone()
            .unwrap_or_else(|| tr(super::strings::INSTALL_BINARY_PATH));
        tr_replace(
            super::strings::WARN_AGENT_MISSING_DETAILS,
            &[
                ("{name}", &acp.name),
                ("{command}", &acp.command),
                ("{hint}", &hint),
            ],
        )
    } else {
        tr_replace(super::strings::DESC_AGENT_ENABLE, &[("{name}", &acp.name)])
    };
    ConfigItem {
        label: ext.name.clone(),
        value: toggle_value,
        source: None,
        inherited: false,
        prefix: None,
        meta: Some(meta),
        warning: acp.enabled && acp.found_path.is_none(),
        description: desc,
        reset_key: None,
        action: ConfigItemAction::OpenExtension(ext.name.clone()),
        space_action: Some(ConfigItemAction::ToggleAcpAgent {
            name: acp.name.clone(),
            enabled: acp.enabled,
        }),
    }
}
