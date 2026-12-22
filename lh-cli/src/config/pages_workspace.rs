use super::{
    extension_view::{ConfigSnapshot, ExtensionSummary},
    model::{ConfigItem, ConfigItemAction},
    pages_core::{bool_item, choice_item, info_item, section_header, text_item},
};
use crate::ui::{tr, tr_replace};

pub(super) fn build_appearance_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    vec![
        section_header(&tr(super::strings::SECTION_THEME)),
        choice_item(
            snapshot,
            "theme",
            &tr(super::strings::LABEL_COLOR_THEME),
            &tr(super::strings::DESC_THEME),
        ),
    ]
}

pub(super) fn build_extensions_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let mut items = vec![action_item(
        &tr(super::strings::LABEL_ADD_EXTENSION),
        &tr(super::strings::DESC_ADD_EXTENSION),
        ConfigItemAction::AddExtension,
    )];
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
        .filter(|ext| ext.provider_id.is_none() && !ext.tools.is_empty())
        .collect();
    let other: Vec<&ExtensionSummary> = snapshot
        .extensions
        .iter()
        .filter(|ext| ext.provider_id.is_none() && ext.tools.is_empty())
        .collect();

    for (group, section) in [
        (providers, super::strings::SECTION_PROVIDERS),
        (tools, super::strings::SECTION_TOOLS),
        (other, super::strings::SECTION_OTHER),
    ] {
        if group.is_empty() {
            continue;
        }
        items.push(section_header(&tr(section)));
        for ext in group {
            items.push(extension_summary_row(ext));
            for decl in &ext.config_keys {
                let full_key = lh_core::extension_config_key_name(&ext.name, &decl.name);
                let human_desc = decl
                    .description
                    .clone()
                    .unwrap_or_else(|| format!("{} ({})", full_key, decl.value_type));
                let mut item = if matches!(decl.value_type.as_str(), "bool" | "boolean") {
                    bool_item(snapshot, &full_key, &decl.name, &human_desc)
                } else {
                    text_item(snapshot, &full_key, &decl.name, &human_desc)
                };
                item.prefix = Some("  ".to_owned());
                items.push(item);
            }
        }
    }
    items
}

fn extension_summary_row(ext: &ExtensionSummary) -> ConfigItem {
    let missing_secrets = ext
        .secrets
        .iter()
        .filter(|secret| !secret.configured)
        .count();
    let role = if let Some(provider_id) = &ext.provider_id {
        tr_replace(
            super::strings::FORMAT_ROLE_PROVIDER,
            &[("{id}", provider_id)],
        )
    } else if ext.tools.len() == 1 {
        tr_replace(
            super::strings::FORMAT_ROLE_TOOL,
            &[("{role}", &tool_role_suffix(&ext.tools[0]))],
        )
    } else if !ext.tools.is_empty() {
        let count = ext.tools.len().to_string();
        tr_replace(super::strings::FORMAT_ROLE_TOOLS, &[("{count}", &count)])
    } else {
        tr(super::strings::KIND_EXTENSION)
    };
    let mut value = tr_replace(
        super::strings::FORMAT_VERSION_SOURCE,
        &[("{version}", &ext.version), ("{source}", &ext.source_label)],
    );
    value.push_str(&format!(" · {role}"));
    if missing_secrets > 0 {
        value.push_str(&format!(
            " · {} {}",
            crate::ui::glyphs::WARN,
            tr(super::strings::LABEL_MISSING_SECRET)
        ));
    }
    ConfigItem {
        label: ext.name.clone(),
        value,
        source: None,
        inherited: false,
        prefix: None,
        meta: None,
        warning: missing_secrets > 0,
        description: extension_detail_text(ext),
        reset_key: None,
        action: ConfigItemAction::SelectOnly,
        space_action: None,
    }
}

fn tool_role_suffix(tool: &super::extension_view::ExtensionToolInfo) -> String {
    match tool.role {
        lh_core::ToolRole::WebSearch => " [web_search]".to_owned(),
        lh_core::ToolRole::WebFetch => " [web_fetch]".to_owned(),
        lh_core::ToolRole::General => String::new(),
    }
}

fn extension_detail_text(ext: &ExtensionSummary) -> String {
    let desc = ext
        .description
        .clone()
        .unwrap_or_else(|| tr(super::strings::DEFAULT_EXTENSION_DESCRIPTION));
    let mut parts = vec![tr_replace(
        super::strings::FORMAT_EXTENSION_LOCATION,
        &[("{description}", &desc), ("{directory}", &ext.directory)],
    )];
    if let Some(provider_id) = &ext.provider_id {
        let unknown_format = tr(super::strings::PROVIDER_FORMAT_UNKNOWN);
        let fmt = ext
            .provider_format
            .as_deref()
            .unwrap_or(unknown_format.as_str());
        parts.push(tr_replace(
            super::strings::FORMAT_PROVIDER_DETAIL,
            &[("{id}", provider_id), ("{format}", fmt)],
        ));
        if let Some(url) = ext
            .provider_base_url
            .as_deref()
            .filter(|url| !url.is_empty())
        {
            parts.push(tr_replace(
                super::strings::FORMAT_PROVIDER_BASE,
                &[("{url}", url)],
            ));
        }
    }
    if !ext.tools.is_empty() {
        let names = ext
            .tools
            .iter()
            .map(|tool| format!("{}{}", tool.name, tool_role_suffix(tool)))
            .collect::<Vec<_>>()
            .join(", ");
        parts.push(tr_replace(
            super::strings::FORMAT_TOOLS_DETAIL,
            &[("{names}", &names)],
        ));
    }
    if !ext.secrets.is_empty() {
        let names = ext
            .secrets
            .iter()
            .map(|secret| {
                let state = if secret.configured {
                    tr(super::strings::STATE_CONFIGURED)
                } else {
                    tr(super::strings::STATE_MISSING)
                };
                tr_replace(
                    super::strings::FORMAT_SECRET_STATE,
                    &[
                        ("{name}", &secret.name),
                        ("{env}", &secret.env_var),
                        ("{state}", &state),
                    ],
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        parts.push(tr_replace(
            super::strings::FORMAT_SECRETS_DETAIL,
            &[("{names}", &names)],
        ));
    }
    parts.join(" ")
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
    ];
    let orphaned: Vec<&super::model::KeyRow> = snapshot
        .keys
        .iter()
        .filter(|row| {
            row.name.starts_with("ext.") && !is_declared_extension_key(snapshot, &row.name)
        })
        .collect();
    if !orphaned.is_empty() {
        items.push(section_header(&tr(
            super::strings::SECTION_ORPHANED_EXTENSION,
        )));
        for row in orphaned {
            items.push(text_item(
                snapshot,
                &row.name,
                &row.name,
                &tr(super::strings::DESC_ORPHANED_EXTENSION),
            ));
        }
    }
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
