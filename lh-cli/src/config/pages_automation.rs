use super::{
    extension_view::{AcpAgentSummary, ConfigSnapshot},
    model::{ConfigItem, ConfigItemAction},
    pages_core::{
        bool_item, choice_item, choice_item_with_options, info_item, parse_csv, section_header,
        source_of, text_item, value_of,
    },
};
use crate::ui::{glyphs, tr, tr_replace};

pub(super) fn build_subagents_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let acp_agents = effective_acp_agents(snapshot);
    let custom_agents = custom_external_agent_names(snapshot, &acp_agents);

    let runner_options = enabled_runner_options(snapshot, &acp_agents, &custom_agents);
    let disabled_acp: Vec<String> = acp_agents
        .iter()
        .filter(|agent| !agent.enabled)
        .map(|agent| agent.name.clone())
        .collect();

    let runner_desc = if disabled_acp.is_empty() {
        tr(super::strings::DESC_RUNNER_DEFAULT)
    } else {
        let names = format_disabled_names(&disabled_acp);
        tr_replace(super::strings::DESC_RUNNER_DISABLED, &[("{names}", &names)])
    };

    let mut items = vec![
        section_header(&tr(super::strings::SECTION_DEFAULTS)),
        bool_item(
            snapshot,
            "subagents.general.enabled",
            &tr(super::strings::LABEL_GENERAL_SUBAGENT),
            &tr(super::strings::DESC_GENERAL_SUBAGENT),
        ),
    ];
    if runner_options.len() > 1 {
        items.push(choice_item_with_options(
            snapshot,
            "subagents.backend",
            &tr(super::strings::LABEL_BACKEND),
            &runner_desc,
            runner_options,
        ));
    }
    items.push(section_header(&tr(super::strings::SECTION_OFFICIAL_ACP)));

    if acp_agents.is_empty() {
        items.push(info_item(
            &tr(super::strings::LABEL_OFFICIAL_ACP),
            &tr(super::strings::STATE_NONE_INSTALLED),
            &tr(super::strings::DESC_INSTALL_ACP),
        ));
    } else {
        for agent in &acp_agents {
            let toggle_value = if agent.enabled {
                format!("{} {}", glyphs::ON, tr(super::strings::STATE_ON))
            } else {
                format!("{} {}", glyphs::OFF, tr(super::strings::STATE_OFF))
            };
            let binary_status = match &agent.found_path {
                Some(path) => tr_replace(super::strings::FORMAT_FOUND, &[("{path}", path)]),
                None if agent.enabled => tr(super::strings::STATE_NOT_FOUND_ALERT),
                None => tr(super::strings::STATE_NOT_FOUND),
            };
            let source = source_of(
                snapshot,
                &format!("subagents.external.{}.enabled", agent.name),
            );
            let meta = source
                .map(|scope| {
                    tr_replace(
                        super::strings::FORMAT_META_SCOPE,
                        &[("{status}", &binary_status), ("{scope}", scope.as_str())],
                    )
                })
                .unwrap_or(binary_status);
            items.push(ConfigItem {
                label: agent.name.clone(),
                value: toggle_value,
                source,
                inherited: false,
                prefix: None,
                meta: Some(meta),
                warning: agent.enabled && agent.found_path.is_none(),
                description: acp_toggle_description(agent),
                reset_key: Some(format!("subagents.external.{}.enabled", agent.name)),
                action: ConfigItemAction::ToggleAcpAgent {
                    name: agent.name.clone(),
                    enabled: agent.enabled,
                },
                space_action: None,
            });
        }
    }

    items.push(ConfigItem {
        label: tr(super::strings::LABEL_ADD_EXTENSION),
        value: String::new(),
        source: None,
        inherited: false,
        prefix: None,
        meta: None,
        warning: false,
        description: tr(super::strings::DESC_ADD_EXTENSION),
        reset_key: None,
        action: ConfigItemAction::AddExtension,
        space_action: None,
    });

    items.push(section_header(&tr(super::strings::SECTION_CUSTOM_ACP)));
    for name in &custom_agents {
        let enabled_key = format!("subagents.external.{name}.enabled");
        let cmd_key = format!("subagents.external.{name}.command");
        let args_key = format!("subagents.external.{name}.args");
        let env_key = format!("subagents.external.{name}.env");
        let desc_key = format!("subagents.external.{name}.description");
        let cmd_val = value_of(snapshot, &cmd_key);
        items.push(bool_item(
            snapshot,
            &enabled_key,
            &tr_replace(
                super::strings::LABEL_EXTERNAL_FIELD,
                &[("{name}", name), ("{field}", "enabled")],
            ),
            &tr(super::strings::DESC_EXTERNAL_ENABLED),
        ));
        items.push(text_item(
            snapshot,
            &cmd_key,
            &tr_replace(
                super::strings::LABEL_EXTERNAL_FIELD,
                &[("{name}", name), ("{field}", "command")],
            ),
            &tr(super::strings::DESC_EXTERNAL_COMMAND),
        ));
        items.push(text_item(
            snapshot,
            &args_key,
            &tr_replace(
                super::strings::LABEL_EXTERNAL_FIELD,
                &[("{name}", name), ("{field}", "args")],
            ),
            &tr(super::strings::DESC_EXTERNAL_ARGS),
        ));
        items.push(text_item(
            snapshot,
            &env_key,
            &tr_replace(
                super::strings::LABEL_EXTERNAL_FIELD,
                &[("{name}", name), ("{field}", "env")],
            ),
            &tr(super::strings::DESC_EXTERNAL_ENV),
        ));
        items.push(text_item(
            snapshot,
            &desc_key,
            &tr_replace(
                super::strings::LABEL_EXTERNAL_FIELD,
                &[("{name}", name), ("{field}", "description")],
            ),
            &tr(super::strings::DESC_EXTERNAL_DESCRIPTION),
        ));
        items.push(ConfigItem {
            label: tr_replace(super::strings::LABEL_REMOVE_EXTERNAL, &[("{name}", name)]),
            value: cmd_val,
            source: None,
            inherited: false,
            prefix: None,
            meta: None,
            warning: false,
            description: tr_replace(super::strings::DESC_REMOVE_EXTERNAL, &[("{name}", name)]),
            reset_key: None,
            action: ConfigItemAction::RemoveExternalAgent { name: name.clone() },
            space_action: None,
        });
    }
    items
}

pub(super) fn build_dynamic_workflows_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let acp_agents = effective_acp_agents(snapshot);
    let custom_agents = custom_external_agent_names(snapshot, &acp_agents);

    let runner_options = enabled_runner_options(snapshot, &acp_agents, &custom_agents);

    let mut items = vec![section_header(&tr(super::strings::SECTION_RUNNER))];
    if runner_options.len() > 1 {
        items.push(choice_item_with_options(
            snapshot,
            "dynamic_workflows.backend",
            &tr(super::strings::LABEL_DEFAULT_WORKFLOW_RUNNER),
            &tr(super::strings::DESC_WORKFLOW_RUNNER),
            runner_options,
        ));
    } else {
        items.push(info_item(
            &tr(super::strings::LABEL_DEFAULT_WORKFLOW_RUNNER),
            &tr(super::strings::STATE_BUILTIN_LH),
            &tr(super::strings::DESC_WORKFLOW_BUILTIN),
        ));
    }
    items.push(section_header(&tr(
        super::strings::SECTION_AVAILABLE_SCRIPTS,
    )));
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

fn effective_acp_agents(snapshot: &ConfigSnapshot) -> Vec<&AcpAgentSummary> {
    if !snapshot.acp_agents.is_empty() {
        return snapshot.acp_agents.iter().collect();
    }
    snapshot
        .extensions
        .iter()
        .filter_map(|ext| ext.acp_agent.as_ref())
        .collect()
}

fn custom_external_agent_names(
    snapshot: &ConfigSnapshot,
    acp_agents: &[&AcpAgentSummary],
) -> Vec<String> {
    snapshot
        .external_agents
        .iter()
        .filter(|name| !acp_agents.iter().any(|agent| agent.name == **name))
        .cloned()
        .collect()
}

fn custom_agent_enabled(snapshot: &ConfigSnapshot, name: &str) -> bool {
    !value_of(snapshot, &format!("subagents.external.{name}.enabled"))
        .trim()
        .eq_ignore_ascii_case("false")
}

fn enabled_runner_options(
    snapshot: &ConfigSnapshot,
    acp_agents: &[&AcpAgentSummary],
    custom_agents: &[String],
) -> Vec<String> {
    let mut options = vec!["lh".to_owned()];
    for agent in acp_agents {
        if agent.enabled && !options.iter().any(|existing| existing == &agent.name) {
            options.push(agent.name.clone());
        }
    }
    for name in custom_agents {
        if custom_agent_enabled(snapshot, name) && !options.iter().any(|existing| existing == name) {
            options.push(name.clone());
        }
    }
    options
}

fn format_disabled_names(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => tr_replace(super::strings::FORMAT_DISABLED_ONE, &[("{name}", one)]),
        [first, second] => tr_replace(
            super::strings::FORMAT_DISABLED_TWO,
            &[("{first}", first), ("{second}", second)],
        ),
        _ => {
            let head = names[..names.len() - 1].join(", ");
            let last = &names[names.len() - 1];
            tr_replace(
                super::strings::FORMAT_DISABLED_MANY,
                &[("{names}", &head), ("{last}", last)],
            )
        }
    }
}

pub(super) fn acp_toggle_description(agent: &AcpAgentSummary) -> String {
    if agent.enabled && agent.found_path.is_none() {
        let hint = agent
            .install_hint
            .clone()
            .unwrap_or_else(|| tr(super::strings::INSTALL_BINARY_AVAILABLE));
        return tr_replace(
            super::strings::WARN_AGENT_MISSING,
            &[
                ("{name}", &agent.name),
                ("{command}", &agent.command),
                ("{hint}", &hint),
            ],
        );
    }
    tr(super::strings::DESC_AGENT_ENABLE_GENERIC)
}
