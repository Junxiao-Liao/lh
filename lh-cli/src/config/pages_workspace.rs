use super::{
    extension_view::{ConfigSnapshot, ExtensionSummary},
    model::{ConfigItem, ConfigItemAction},
    pages_core::{info_item, section_header, text_item},
};
use crate::ui::{tr, tr_replace};

pub(super) fn build_appearance_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    vec![
        section_header(&tr(super::strings::SECTION_THEME)),
        super::pages_core::choice_item(
            snapshot,
            "theme",
            &tr(super::strings::LABEL_COLOR_THEME),
            &tr(super::strings::DESC_THEME),
        ),
    ]
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ExtensionSection {
    CoreProviders,
    Mcp,
    Search,
    FetchScrape,
    AllInOne,
    Custom,
}

impl ExtensionSection {
    const ALL: &'static [Self] = &[
        Self::CoreProviders,
        Self::Mcp,
        Self::Search,
        Self::FetchScrape,
        Self::AllInOne,
        Self::Custom,
    ];

    fn title_key(self) -> &'static str {
        match self {
            Self::CoreProviders => super::strings::SECTION_CORE_PROVIDERS,
            Self::Mcp => super::strings::SECTION_MCP,
            Self::Search => super::strings::SECTION_SEARCH,
            Self::FetchScrape => super::strings::SECTION_FETCH_SCRAPE,
            Self::AllInOne => super::strings::SECTION_ALL_IN_ONE,
            Self::Custom => super::strings::SECTION_CUSTOM,
        }
    }
}

fn classify_extension(ext: &ExtensionSummary) -> ExtensionSection {
    if ext.name == "mcp" {
        return ExtensionSection::Mcp;
    }
    if ext.provider_id.is_some()
        || (ext.is_official && matches!(ext.name.as_str(), "web_fetch" | "web_search"))
    {
        return ExtensionSection::CoreProviders;
    }
    if ext.is_official {
        if ext.name.starts_with("search_") {
            return ExtensionSection::Search;
        }
        if ext.name.starts_with("fetch_") {
            return ExtensionSection::FetchScrape;
        }
        if ext.name.starts_with("web_") {
            return ExtensionSection::AllInOne;
        }
    }
    let has_search = ext
        .tools
        .iter()
        .any(|tool| tool.role == lh_core::api::tools::ToolRole::WebSearch);
    let has_fetch = ext
        .tools
        .iter()
        .any(|tool| tool.role == lh_core::api::tools::ToolRole::WebFetch);
    if has_search && has_fetch {
        ExtensionSection::AllInOne
    } else if has_search {
        ExtensionSection::Search
    } else if has_fetch {
        ExtensionSection::FetchScrape
    } else {
        ExtensionSection::Custom
    }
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

    for &section in ExtensionSection::ALL {
        let group: Vec<&ExtensionSummary> = snapshot
            .extensions
            .iter()
            .filter(|ext| classify_extension(ext) == section)
            .collect();
        if group.is_empty() {
            continue;
        }
        items.push(section_header(&tr(section.title_key())));
        for ext in group {
            items.push(extension_summary_row(ext, snapshot));
        }
    }
    items
}

fn extension_summary_row(ext: &ExtensionSummary, snapshot: &ConfigSnapshot) -> ConfigItem {
    let needs_config = ext.needs_config();
    let status_badge = if needs_config && !ext.enabled {
        tr(super::strings::EXT_BADGE_NEEDS_CONFIG)
    } else if ext.enabled {
        if needs_config {
            format!(
                "{} {}",
                tr(super::strings::EXT_BADGE_ON),
                tr(super::strings::EXT_BADGE_NEEDS_CONFIG)
            )
        } else {
            tr(super::strings::EXT_BADGE_ON)
        }
    } else {
        tr(super::strings::EXT_BADGE_OFF)
    };
    let role = if let Some(provider_id) = &ext.provider_id {
        tr_replace(
            super::strings::FORMAT_ROLE_PROVIDER,
            &[("{id}", provider_id)],
        )
    } else if ext.manages_mcp_servers() {
        let names: std::collections::BTreeSet<&str> = snapshot
            .mcp_servers
            .iter()
            .map(|server| server.name.as_str())
            .collect();
        let count = names.len().to_string();
        tr_replace(super::strings::MCP_SERVER_COUNT, &[("{count}", &count)])
    } else if ext.tools.len() == 1
        && let Some(only) = ext.tools.first()
    {
        tr_replace(
            super::strings::FORMAT_ROLE_TOOL,
            &[("{role}", &tool_role_suffix(only))],
        )
    } else if !ext.tools.is_empty() {
        let count = ext.tools.len().to_string();
        tr_replace(super::strings::FORMAT_ROLE_TOOLS, &[("{count}", &count)])
    } else {
        tr(super::strings::KIND_EXTENSION)
    };
    let version_source = tr_replace(
        super::strings::FORMAT_VERSION_SOURCE,
        &[("{version}", &ext.version), ("{source}", &ext.source_label)],
    );
    let mut value = format!("{status_badge} · {version_source} · {role}");
    let missing_secrets = ext
        .secrets
        .iter()
        .filter(|secret| !secret.configured)
        .count();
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
        source: ext.enabled_scope,
        inherited: false,
        prefix: None,
        meta: ext.enabled_scope.map(|scope| scope.as_str().to_owned()),
        warning: needs_config || (ext.enabled && missing_secrets > 0),
        description: extension_detail_text(ext),
        reset_key: None,
        action: ConfigItemAction::OpenExtensionConfig(ext.name.clone()),
        space_action: Some(ConfigItemAction::ToggleExtensionEnabled {
            name: ext.name.clone(),
            current: ext.enabled,
        }),
    }
}

fn tool_role_suffix(tool: &super::extension_view::ExtensionToolInfo) -> String {
    match tool.role {
        lh_core::api::tools::ToolRole::WebSearch => " [web_search]".to_owned(),
        lh_core::api::tools::ToolRole::WebFetch => " [web_fetch]".to_owned(),
        lh_core::api::tools::ToolRole::General => String::new(),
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
    if !ext.validation_issues.is_empty() {
        let issues = ext
            .validation_issues
            .iter()
            .map(|issue| issue.message.as_str())
            .collect::<Vec<_>>()
            .join("; ");
        parts.push(issues);
    }
    parts.join(" ")
}

pub(super) fn build_diagnostics_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let mut items = vec![
        section_header(&tr(super::strings::SECTION_STORAGE_LIMITS)),
        text_item(
            snapshot,
            "storage.max_sessions_per_project",
            &tr(super::strings::LABEL_MAX_SESSIONS),
            &tr(super::strings::DESC_MAX_SESSIONS),
        ),
        text_item(
            snapshot,
            "storage.max_deep_research_runs_per_project",
            &tr(super::strings::LABEL_MAX_RESEARCH_RUNS),
            &tr(super::strings::DESC_MAX_RESEARCH_RUNS),
        ),
        text_item(
            snapshot,
            "storage.max_session_age_days",
            &tr(super::strings::LABEL_MAX_AGE_DAYS),
            &tr(super::strings::DESC_MAX_AGE_DAYS),
        ),
        byte_count_item(
            snapshot,
            "storage.max_project_bytes",
            &tr(super::strings::LABEL_MAX_PROJECT_BYTES),
            &tr(super::strings::DESC_MAX_PROJECT_BYTES),
        ),
        section_header(&tr(super::strings::SECTION_DEBUG_LOG)),
        byte_count_item(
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

fn byte_count_item(
    snapshot: &ConfigSnapshot,
    key: &str,
    label: &str,
    description: &str,
) -> ConfigItem {
    let item = text_item(snapshot, key, label, description);
    let value = item.value.trim().parse::<u64>().map_or_else(
        |_| item.value.clone(),
        |bytes| format!("{bytes} ({})", crate::cli_ui::format_bytes(bytes)),
    );
    ConfigItem { value, ..item }
}

fn is_declared_extension_key(snapshot: &ConfigSnapshot, full_key: &str) -> bool {
    snapshot.extensions.iter().any(|ext| {
        ext.config_keys.iter().any(|decl| {
            lh_core::api::extensions::extension_config_key_name(&ext.name, &decl.name) == full_key
        })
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
