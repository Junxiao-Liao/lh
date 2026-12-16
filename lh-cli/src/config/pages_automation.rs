use super::{
    extension_view::ConfigSnapshot,
    model::{ConfigItem, ConfigItemAction},
    pages_core::{
        bool_item, choice_item, info_item, parse_csv, section_header, source_of, text_item,
        value_of,
    },
};
use crate::ui::{glyphs, tr, tr_replace};

pub(super) fn build_subagents_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    vec![
        section_header(&tr(super::strings::SECTION_DEFAULTS)),
        bool_item(
            snapshot,
            "subagents.general.enabled",
            &tr(super::strings::LABEL_GENERAL_SUBAGENT),
            &tr(super::strings::DESC_GENERAL_SUBAGENT),
        ),
        info_item(
            &tr(super::strings::LABEL_BACKEND),
            &tr(super::strings::STATE_BUILTIN_LH),
            &tr(super::strings::DESC_RUNNER_DEFAULT),
        ),
    ]
}

pub(super) fn build_dynamic_workflows_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let mut items = vec![
        section_header(&tr(super::strings::SECTION_RUNNER)),
        info_item(
            &tr(super::strings::LABEL_DEFAULT_WORKFLOW_RUNNER),
            &tr(super::strings::STATE_BUILTIN_LH),
            &tr(super::strings::DESC_WORKFLOW_BUILTIN),
        ),
        section_header(&tr(super::strings::SECTION_AVAILABLE_SCRIPTS)),
    ];
    if snapshot.workflows.is_empty() {
        items.push(info_item(
            &tr(super::strings::LABEL_AVAILABLE_SCRIPTS),
            &tr(super::strings::STATE_NONE_FOUND),
            &tr(super::strings::DESC_NO_SCRIPTS),
        ));
    } else {
        for file in &snapshot.workflows {
            let path = file.path.display().to_string();
            items.push(info_item(
                &tr_replace(super::strings::LABEL_SCRIPT, &[("{name}", &file.name)]),
                file.origin.as_str(),
                &tr_replace(
                    super::strings::DESC_SCRIPT_RUN,
                    &[("{path}", &path), ("{name}", &file.name)],
                ),
            ));
        }
    }
    items
}

pub(super) fn build_research_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let active_search = parse_csv(&value_of(snapshot, "research.search_tools"));
    let active_fetch = parse_csv(&value_of(snapshot, "research.fetch_tools"));

    let mut items = vec![
        section_header(&tr(super::strings::SECTION_DEFAULTS)),
        choice_item(
            snapshot,
            "research.default_depth",
            &tr(super::strings::LABEL_DEFAULT_DEPTH),
            &tr(super::strings::DESC_RESEARCH_DEPTH),
        ),
        bool_item(
            snapshot,
            "research.parallel",
            &tr(super::strings::LABEL_PARALLEL_GATHERING),
            &tr(super::strings::DESC_RESEARCH_PARALLEL),
        ),
        section_header(&tr(super::strings::SECTION_SEARCH_TOOLS)),
    ];

    if snapshot.search_tools.is_empty() {
        items.push(info_item(
            &tr(super::strings::LABEL_AVAILABLE_SEARCH_TOOLS),
            &tr(super::strings::STATE_NONE_INSTALLED),
            &tr(super::strings::DESC_INSTALL_SEARCH),
        ));
    } else {
        for tool in &snapshot.search_tools {
            let enabled = active_search.is_empty() || active_search.iter().any(|t| t == tool);
            let mode_note = if active_search.is_empty() {
                tr(super::strings::STATE_AUTO)
            } else if enabled {
                tr(super::strings::STATE_ON)
            } else {
                tr(super::strings::STATE_OFF)
            };
            items.push(ConfigItem {
                label: tool.clone(),
                value: if active_search.is_empty() {
                    mode_note
                } else {
                    format!(
                        "{} {}",
                        if enabled { glyphs::ON } else { glyphs::OFF },
                        mode_note
                    )
                },
                source: source_of(snapshot, "research.search_tools"),
                inherited: false,
                prefix: None,
                meta: source_of(snapshot, "research.search_tools").map(|s| s.as_str().to_owned()),
                warning: false,
                description: tr(super::strings::DESC_TOGGLE_SEARCH),
                reset_key: Some("research.search_tools".to_owned()),
                action: ConfigItemAction::ToggleToolInList {
                    key: "research.search_tools".to_owned(),
                    tool_name: tool.clone(),
                    enabled,
                },
                space_action: None,
            });
        }
    }
    if !snapshot.search_tools.is_empty() || source_of(snapshot, "research.search_tools").is_some() {
        items.push(text_item(
            snapshot,
            "research.search_tools",
            &tr(super::strings::LABEL_CUSTOM_SEARCH_CSV),
            &tr(super::strings::DESC_CUSTOM_SEARCH),
        ));
    }

    items.push(section_header(&tr(super::strings::SECTION_FETCH_TOOLS)));
    if snapshot.fetch_tools.is_empty() {
        items.push(info_item(
            &tr(super::strings::LABEL_AVAILABLE_FETCH_TOOLS),
            &tr(super::strings::STATE_NONE_INSTALLED),
            &tr(super::strings::DESC_INSTALL_FETCH),
        ));
    } else {
        for tool in &snapshot.fetch_tools {
            let enabled = active_fetch.is_empty() || active_fetch.iter().any(|t| t == tool);
            let mode_note = if active_fetch.is_empty() {
                tr(super::strings::STATE_AUTO)
            } else if enabled {
                tr(super::strings::STATE_ON)
            } else {
                tr(super::strings::STATE_OFF)
            };
            items.push(ConfigItem {
                label: tool.clone(),
                value: if active_fetch.is_empty() {
                    mode_note
                } else {
                    format!(
                        "{} {}",
                        if enabled { glyphs::ON } else { glyphs::OFF },
                        mode_note
                    )
                },
                source: source_of(snapshot, "research.fetch_tools"),
                inherited: false,
                prefix: None,
                meta: source_of(snapshot, "research.fetch_tools").map(|s| s.as_str().to_owned()),
                warning: false,
                description: tr(super::strings::DESC_TOGGLE_FETCH),
                reset_key: Some("research.fetch_tools".to_owned()),
                action: ConfigItemAction::ToggleToolInList {
                    key: "research.fetch_tools".to_owned(),
                    tool_name: tool.clone(),
                    enabled,
                },
                space_action: None,
            });
        }
    }
    if !snapshot.fetch_tools.is_empty() || source_of(snapshot, "research.fetch_tools").is_some() {
        items.push(text_item(
            snapshot,
            "research.fetch_tools",
            &tr(super::strings::LABEL_CUSTOM_FETCH_CSV),
            &tr(super::strings::DESC_CUSTOM_FETCH),
        ));
    }
    items
}
