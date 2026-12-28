use std::collections::BTreeSet;

use lh_core::api::extensions::ConfigValidationIssue;
use lh_core::api::tools::ToolRole;

use super::{
    extension_view::{ConfigSnapshot, ExtensionSummary},
    model::{ConfigItem, ConfigItemAction, ValueTone},
    pages_core::{info_item, on_off},
    strings,
};
use crate::ui::{tr, tr_replace};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ExtensionSection {
    WebTools,
    Mcp,
    Search,
    FetchScrape,
    AllInOne,
    Custom,
    ModelProviders,
}

impl ExtensionSection {
    const ALL: &'static [Self] = &[
        Self::WebTools,
        Self::Mcp,
        Self::Search,
        Self::FetchScrape,
        Self::AllInOne,
        Self::Custom,
        Self::ModelProviders,
    ];

    fn title_key(self) -> &'static str {
        match self {
            Self::WebTools => strings::SECTION_WEB_TOOLS,
            Self::Mcp => strings::SECTION_MCP,
            Self::Search => strings::SECTION_SEARCH,
            Self::FetchScrape => strings::SECTION_FETCH_SCRAPE,
            Self::AllInOne => strings::SECTION_ALL_IN_ONE,
            Self::Custom => strings::SECTION_CUSTOM,
            Self::ModelProviders => strings::SECTION_MODEL_PROVIDERS,
        }
    }
}

fn classify_extension(ext: &ExtensionSummary) -> ExtensionSection {
    if ext.name == "mcp" {
        return ExtensionSection::Mcp;
    }
    if ext.provider_id.is_some() {
        return ExtensionSection::ModelProviders;
    }
    if ext.is_official && matches!(ext.name.as_str(), "web_fetch" | "web_read" | "web_search") {
        return ExtensionSection::WebTools;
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
        .any(|tool| tool.role == ToolRole::WebSearch);
    let has_fetch = ext.tools.iter().any(|tool| tool.role == ToolRole::WebFetch);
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
    let add = ConfigItem::new(
        tr(strings::LABEL_ADD_EXTENSION),
        ConfigItemAction::AddExtension,
    );
    let none_installed = snapshot
        .extensions
        .is_empty()
        .then(|| info_item(&tr(strings::LABEL_NO_EXTENSIONS), "", ""));
    let sections = ExtensionSection::ALL.iter().flat_map(|section| {
        let rows: Vec<ConfigItem> = snapshot
            .extensions
            .iter()
            .filter(|ext| classify_extension(ext) == *section)
            .map(|ext| extension_item(ext, snapshot))
            .collect();
        let heading = (!rows.is_empty()).then(|| ConfigItem::heading(tr(section.title_key())));
        heading.into_iter().chain(rows)
    });
    std::iter::once(add)
        .chain(none_installed)
        .chain(sections)
        .collect()
}

fn extension_item(ext: &ExtensionSummary, snapshot: &ConfigSnapshot) -> ConfigItem {
    let (state, tone) = on_off(ext.enabled);
    let needs = missing_names(ext);
    let details = needs.or_else(|| {
        ext.manages_mcp_servers().then(|| {
            let names: BTreeSet<&str> = snapshot
                .mcp_servers
                .iter()
                .map(|server| server.name.as_str())
                .collect();
            match names.len() {
                1 => tr(strings::MCP_ONE_SERVER),
                count => tr_replace(
                    strings::MCP_SERVER_COUNT,
                    &[("{count}", &count.to_string())],
                ),
            }
        })
    });
    let tone = if ext.enabled && ext.needs_config() {
        ValueTone::Warning
    } else {
        tone
    };
    let value = std::iter::once(state)
        .chain(details)
        .collect::<Vec<_>>()
        .join(" · ");
    ConfigItem {
        space_action: Some(ConfigItemAction::ToggleExtensionEnabled {
            name: ext.name.clone(),
            current: ext.enabled,
        }),
        ..ConfigItem::new(
            ext.name.clone(),
            ConfigItemAction::OpenExtensionConfig(ext.name.clone()),
        )
        .with_value(value, tone)
        .with_note(extension_about(ext))
        .saved_in(ext.enabled_scope)
    }
}

fn missing_names(ext: &ExtensionSummary) -> Option<String> {
    let names: Vec<&str> = ext
        .validation_issues
        .iter()
        .map(|issue| issue_field_name(ext, issue))
        .collect();
    (!names.is_empty())
        .then(|| tr_replace(strings::FORMAT_NEEDS, &[("{names}", &names.join(", "))]))
}

fn issue_field_name<'a>(ext: &'a ExtensionSummary, issue: &'a ConfigValidationIssue) -> &'a str {
    let config_label = ext
        .config_keys
        .iter()
        .find(|decl| decl.name == issue.key)
        .and_then(|decl| decl.label.as_deref());
    let secret_label = ext
        .secrets
        .iter()
        .find(|secret| secret.name == issue.key)
        .and_then(|secret| secret.label.as_deref());
    config_label.or(secret_label).unwrap_or(&issue.key)
}

pub(super) fn extension_about(ext: &ExtensionSummary) -> String {
    let version = tr_replace(strings::FORMAT_VERSION, &[("{version}", &ext.version)]);
    let source = (!ext.is_official).then(|| ext.source_label.clone());
    let not_updated = ext
        .left_out_of_updates
        .then(|| tr(strings::EXTENSION_NOT_UPDATED));
    let provider = ext
        .provider_id
        .as_ref()
        .filter(|id| **id != ext.name)
        .map(|id| tr_replace(strings::FORMAT_PROVIDER, &[("{id}", id)]));
    let format = ext.provider_format.clone();
    let base_url = ext.provider_base_url.clone().filter(|url| !url.is_empty());
    let tools = (!ext.tools.is_empty()).then(|| {
        let names: Vec<&str> = ext.tools.iter().map(|tool| tool.name.as_str()).collect();
        tr_replace(strings::FORMAT_TOOLS, &[("{names}", &names.join(", "))])
    });
    let facts = [
        Some(version),
        source,
        not_updated,
        provider,
        format,
        base_url,
        tools,
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    ext.description
        .clone()
        .into_iter()
        .chain([facts])
        .collect::<Vec<_>>()
        .join("\n")
}
