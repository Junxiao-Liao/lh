use lh_core::api::deep_research::DeepResearchToolSelection;

use super::{
    extension_view::ConfigSnapshot,
    model::{ConfigItem, ConfigItemAction, ValueTone},
    pages_core::{bool_item, choice_item, info_item, on_off, source_of, value_of},
};
use crate::ui::{glyphs, tr};

pub(super) fn build_deep_research_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let mut items = vec![
        ConfigItem::heading(tr(super::strings::SECTION_DEFAULTS)),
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
        ConfigItem::heading(tr(super::strings::SECTION_SEARCH_TOOLS)),
    ];
    add_tool_section(
        &mut items,
        snapshot,
        &ToolSectionSpec {
            key: "deep_research.search_tools",
            available: &snapshot.search_tools,
            behavior: &tr(super::strings::DESC_SEARCH_BEHAVIOR),
            available_label: &tr(super::strings::LABEL_AVAILABLE_SEARCH_TOOLS),
            install_description: &tr(super::strings::DESC_INSTALL_SEARCH),
            toggle_description: &tr(super::strings::DESC_TOGGLE_SEARCH),
        },
    );
    items.push(ConfigItem::heading(tr(super::strings::SECTION_FETCH_TOOLS)));
    add_tool_section(
        &mut items,
        snapshot,
        &ToolSectionSpec {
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
    spec: &ToolSectionSpec<'_>,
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
    let mut behavior_row = info_item(&tr(super::strings::LABEL_BEHAVIOR), behavior, "");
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
            format!("{} {state}", glyphs::ON)
        }
        DeepResearchToolSelection::Selected(selected) if selected.is_empty() => {
            format!(
                "{} {}",
                glyphs::OFF,
                tr(super::strings::STATE_DISABLED_ZERO)
            )
        }
        DeepResearchToolSelection::Selected(_) => {
            format!(
                "{} {}",
                glyphs::OFF,
                tr(super::strings::STATE_SELECTED_ONLY)
            )
        }
    };
    let mode_tone = if matches!(selection, DeepResearchToolSelection::AllInstalled) {
        ValueTone::On
    } else {
        ValueTone::Muted
    };
    let use_all = ConfigItemAction::UseAllInstalled {
        key: key.to_owned(),
    };
    items.push(
        ConfigItem::new(tr(super::strings::LABEL_USE_ALL_INSTALLED), use_all)
            .with_value(mode_value, mode_tone)
            .with_note(tr(super::strings::DESC_USE_ALL_INSTALLED))
            .saved_in(source),
    );

    for tool in available {
        let enabled = match &selection {
            DeepResearchToolSelection::AllInstalled => true,
            DeepResearchToolSelection::Selected(selected) => {
                selected.iter().any(|name| name == tool)
            }
        };
        let (state, tone) = on_off(enabled);
        let state = if source.is_none() && enabled {
            format!("{} {}", glyphs::ON, tr(super::strings::STATE_ON_DEFAULT))
        } else {
            state
        };
        let toggle = ConfigItemAction::ToggleToolInList {
            key: key.to_owned(),
            tool_name: tool.clone(),
            enabled,
        };
        items.push(
            ConfigItem::new(tool.clone(), toggle)
                .with_value(state, tone)
                .with_note(toggle_description)
                .saved_in(source),
        );
    }
}
