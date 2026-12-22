use lh_core::DeepResearchToolSelection;

use super::{
    extension_view::ConfigSnapshot,
    model::{ConfigItem, ConfigItemAction},
    pages_core::{bool_item, choice_item, info_item, section_header, source_of, value_of},
};
use crate::ui::{glyphs, tr};

pub(super) fn build_deep_research_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let mut items = vec![
        section_header(&tr(super::strings::SECTION_DEFAULTS)),
        choice_item(
            snapshot,
            "deep_research.default_depth",
            &tr(super::strings::LABEL_DEFAULT_DEPTH),
            &tr(super::strings::DESC_DEEP_RESEARCH_DEPTH),
        ),
        bool_item(
            snapshot,
            "deep_research.parallel",
            &tr(super::strings::LABEL_PARALLEL_GATHERING),
            &tr(super::strings::DESC_DEEP_RESEARCH_PARALLEL),
        ),
        section_header(&tr(super::strings::SECTION_SEARCH_TOOLS)),
    ];
    add_tool_section(
        &mut items,
        snapshot,
        ToolSectionSpec {
            key: "deep_research.search_tools",
            available: &snapshot.search_tools,
            behavior: &tr(super::strings::DESC_SEARCH_BEHAVIOR),
            available_label: &tr(super::strings::LABEL_AVAILABLE_SEARCH_TOOLS),
            install_description: &tr(super::strings::DESC_INSTALL_SEARCH),
            toggle_description: &tr(super::strings::DESC_TOGGLE_SEARCH),
        },
    );
    items.push(section_header(&tr(super::strings::SECTION_FETCH_TOOLS)));
    add_tool_section(
        &mut items,
        snapshot,
        ToolSectionSpec {
            key: "deep_research.fetch_tools",
            available: &snapshot.fetch_tools,
            behavior: &tr(super::strings::DESC_FETCH_BEHAVIOR),
            available_label: &tr(super::strings::LABEL_AVAILABLE_FETCH_TOOLS),
            install_description: &tr(super::strings::DESC_INSTALL_FETCH),
            toggle_description: &tr(super::strings::DESC_TOGGLE_FETCH),
        },
    );
    items
}

struct ToolSectionSpec<'a> {
    key: &'a str,
    available: &'a [String],
    behavior: &'a str,
    available_label: &'a str,
    install_description: &'a str,
    toggle_description: &'a str,
}

fn add_tool_section(
    items: &mut Vec<ConfigItem>,
    snapshot: &ConfigSnapshot,
    spec: ToolSectionSpec<'_>,
) {
    let key = spec.key;
    let available = spec.available;
    let behavior = spec.behavior;
    let available_label = spec.available_label;
    let install_description = spec.install_description;
    let toggle_description = spec.toggle_description;
    if available.is_empty() {
        items.push(info_item(
            available_label,
            &tr(super::strings::STATE_NONE_INSTALLED),
            install_description,
        ));
        return;
    }
    let mut behavior_row = info_item(
        &tr(super::strings::LABEL_BEHAVIOR),
        behavior,
        behavior,
    );
    behavior_row.action = ConfigItemAction::SelectOnly;
    items.push(behavior_row);

    let selection = DeepResearchToolSelection::parse(&value_of(snapshot, key)).unwrap_or_default();
    let source = source_of(snapshot, key);
    let mode_value = match &selection {
        DeepResearchToolSelection::AllInstalled => {
            let state = if source.is_none() {
                tr(super::strings::STATE_ALL_INSTALLED_DEFAULT)
            } else {
                tr(super::strings::STATE_ALL_INSTALLED)
            };
            format!("{}  {state}", glyphs::ON)
        }
        DeepResearchToolSelection::Selected(selected) if selected.is_empty() => {
            format!(
                "{}  {}",
                glyphs::OFF,
                tr(super::strings::STATE_DISABLED_ZERO)
            )
        }
        DeepResearchToolSelection::Selected(_) => {
            format!(
                "{}  {}",
                glyphs::OFF,
                tr(super::strings::STATE_SELECTED_ONLY)
            )
        }
    };
    items.push(ConfigItem {
        label: tr(super::strings::LABEL_USE_ALL_INSTALLED),
        value: mode_value,
        source,
        inherited: false,
        prefix: None,
        meta: source.map(|scope| scope.as_str().to_owned()),
        warning: false,
        description: tr(super::strings::DESC_USE_ALL_INSTALLED),
        reset_key: None,
        action: ConfigItemAction::UseAllInstalled {
            key: key.to_owned(),
        },
        space_action: None,
    });

    for tool in available {
        let enabled = match &selection {
            DeepResearchToolSelection::AllInstalled => true,
            DeepResearchToolSelection::Selected(selected) => {
                selected.iter().any(|name| name == tool)
            }
        };
        let state = match (&selection, enabled) {
            (DeepResearchToolSelection::AllInstalled, true) => tr(super::strings::STATE_ON_DEFAULT),
            (_, true) => tr(super::strings::STATE_ON),
            (_, false) => tr(super::strings::STATE_OFF),
        };
        items.push(ConfigItem {
            label: tool.clone(),
            value: format!(
                "{} {}",
                if enabled { glyphs::ON } else { glyphs::OFF },
                state
            ),
            source,
            inherited: false,
            prefix: None,
            meta: source.map(|scope| scope.as_str().to_owned()),
            warning: false,
            description: toggle_description.to_owned(),
            reset_key: None,
            action: ConfigItemAction::ToggleToolInList {
                key: key.to_owned(),
                tool_name: tool.clone(),
                enabled,
            },
            space_action: None,
        });
    }
}
