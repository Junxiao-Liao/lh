use lh_core::{ThinkingValue, WriteScope, infer_thinking, select_level};
use rust_i18n::t;

use super::{
    extension_view::{AcpAgentSummary, ConfigSnapshot, ExtensionSummary},
    grants::GrantEntry,
    surface::KeyRow,
};
use crate::{
    models::{ModelSlot, format_effort, resolve_slot, short_model_name},
    ui::glyphs,
};

fn tr(key: &str) -> String {
    t!(key).to_string()
}

fn tr_replace(key: &str, replacements: &[(&str, String)]) -> String {
    let mut text = tr(key);
    for (token, value) in replacements {
        text = text.replace(token, value);
    }
    text
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigPageGroup {
    Core,
    Automation,
    Workspace,
}

impl ConfigPageGroup {
    pub const ALL: &'static [ConfigPageGroup] =
        &[Self::Core, Self::Automation, Self::Workspace];

    pub fn title(self) -> String {
        match self {
            Self::Core => tr(super::strings::GROUP_CORE),
            Self::Automation => tr(super::strings::GROUP_AUTOMATION),
            Self::Workspace => tr(super::strings::GROUP_WORKSPACE),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigPageId {
    Models,
    Approvals,
    Editing,
    Subagents,
    DynamicWorkflows,
    Research,
    Extensions,
    Appearance,
    Diagnostics,
}

impl ConfigPageId {
    pub const ALL: &'static [ConfigPageId] = &[
        ConfigPageId::Models,
        ConfigPageId::Approvals,
        ConfigPageId::Editing,
        ConfigPageId::Subagents,
        ConfigPageId::DynamicWorkflows,
        ConfigPageId::Research,
        ConfigPageId::Extensions,
        ConfigPageId::Appearance,
        ConfigPageId::Diagnostics,
    ];

    pub fn group(self) -> ConfigPageGroup {
        match self {
            Self::Models | Self::Approvals | Self::Editing => ConfigPageGroup::Core,
            Self::Subagents | Self::DynamicWorkflows | Self::Research => {
                ConfigPageGroup::Automation
            }
            Self::Extensions | Self::Appearance | Self::Diagnostics => ConfigPageGroup::Workspace,
        }
    }

    pub fn title(self) -> String {
        match self {
            Self::Models => tr(super::strings::PAGE_MODELS),
            Self::Approvals => tr(super::strings::PAGE_APPROVALS),
            Self::Editing => tr(super::strings::PAGE_EDITING),
            Self::Subagents => tr(super::strings::PAGE_SUBAGENTS),
            Self::DynamicWorkflows => tr(super::strings::PAGE_WORKFLOWS),
            Self::Research => tr(super::strings::PAGE_RESEARCH),
            Self::Extensions => tr(super::strings::PAGE_EXTENSIONS),
            Self::Appearance => tr(super::strings::PAGE_APPEARANCE),
            Self::Diagnostics => tr(super::strings::PAGE_DIAGNOSTICS),
        }
    }

    pub fn summary(self) -> String {
        match self {
            Self::Models => tr(super::strings::SUMMARY_MODELS),
            Self::Approvals => tr(super::strings::SUMMARY_APPROVALS),
            Self::Editing => tr(super::strings::SUMMARY_EDITING),
            Self::Subagents => tr(super::strings::SUMMARY_SUBAGENTS),
            Self::DynamicWorkflows => tr(super::strings::SUMMARY_WORKFLOWS),
            Self::Research => tr(super::strings::SUMMARY_RESEARCH),
            Self::Extensions => tr(super::strings::SUMMARY_EXTENSIONS),
            Self::Appearance => tr(super::strings::SUMMARY_APPEARANCE),
            Self::Diagnostics => tr(super::strings::SUMMARY_DIAGNOSTICS),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigRoute {
    Hub,
    Page(ConfigPageId),
    Extension(String),
}

#[derive(Clone, Debug)]
pub enum ConfigItemAction {
    SectionHeader,
    OpenPage(ConfigPageId),
    OpenExtension(String),
    ConnectProvider,
    ToggleBool { key: String, current: bool },
    ToggleAcpAgent { name: String, enabled: bool },
    PickChoice { key: String, label: String, options: Vec<String> },
    PickModelSlot(ModelSlot),
    EditText { key: String, label: String },
    ToggleToolInList { key: String, tool_name: String, enabled: bool },
    AddExtension,
    ReloadExtensions,
    RemoveExternalAgent { name: String },
    RevokeGrant(GrantEntry),
    AddCustomKey,
    InfoOnly,
}

#[derive(Clone, Debug)]
pub struct ConfigItem {
    pub label: String,
    pub value: String,
    pub source: Option<WriteScope>,
    pub inherited: bool,
    pub prefix: Option<String>,
    pub meta: Option<String>,
    pub warning: bool,
    pub description: String,
    pub reset_key: Option<String>,
    pub action: ConfigItemAction,
    pub space_action: Option<ConfigItemAction>,
}

impl ConfigItem {
    pub fn is_section_header(&self) -> bool {
        matches!(self.action, ConfigItemAction::SectionHeader)
    }

    pub fn is_selectable(&self) -> bool {
        !matches!(
            self.action,
            ConfigItemAction::SectionHeader | ConfigItemAction::InfoOnly
        )
    }

    pub fn display_row(&self) -> String {
        let prefix = self.prefix.as_deref().unwrap_or("");
        let scope = self
            .meta
            .as_deref()
            .or_else(|| self.source.map(WriteScope::as_str))
            .map(|s| format!(" ({s})"))
            .unwrap_or_default();
        if self.value.is_empty() {
            format!("{prefix}{}{scope}", self.label)
        } else {
            format!("{prefix}{}: {}{scope}", self.label, self.value)
        }
    }
}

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
                label: page.title().to_owned(),
                value,
                source: None,
                inherited: false,
                prefix: None,
                meta: None,
                warning: false,
                description: page.summary().to_owned(),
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
        choice_item(snapshot, "edit.mode", &tr(super::strings::LABEL_EDITING_MODE), &desc),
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
    let mut mode_item = choice_item(snapshot, "approval.mode", &tr(super::strings::LABEL_PERMISSION_MODE), &mode_desc);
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
                label: tr_replace(super::strings::FORMAT_REVOKE_GRANT, &[("{scope}", scope.to_owned()), ("{label}", grant.label.clone())]),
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

fn build_appearance_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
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
        &tr_replace(super::strings::FORMAT_VERSION_SOURCE, &[("{version}", ext.version.clone()), ("{source}", ext.source_label.clone())]),
        &tr_replace(super::strings::FORMAT_EXTENSION_LOCATION, &[("{description}", desc.clone()), ("{directory}", ext.directory.clone())]),
    ));

    if let Some(acp) = &ext.acp_agent {
        let (binary_val, binary_desc, warn) = match &acp.found_path {
            Some(path) => (
                tr_replace(super::strings::FORMAT_FOUND, &[("{path}", path.clone())]),
                tr_replace(super::strings::FORMAT_BINARY_FOUND, &[("{command}", acp.command.clone()), ("{path}", path.clone())]),
                false,
            ),
            None => {
                let hint = acp
                    .install_hint
                    .clone()
                    .unwrap_or_else(|| tr(super::strings::INSTALL_AGENT_BINARY));
                (
                    tr(super::strings::STATE_NOT_FOUND_ALERT),
                    tr_replace(super::strings::FORMAT_BINARY_MISSING, &[("{command}", acp.command.clone()), ("{hint}", hint)]),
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
            &tr_replace(super::strings::FORMAT_PROVIDER_BASE, &[("{url}", url.to_owned())]),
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
                    &[("{env}", secret.env_var.clone())],
                )
            });
            let mut item = info_item(
                &tr_replace(
                    super::strings::LABEL_EXTENSION_SECRET,
                    &[("{name}", secret.name.clone())],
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

fn build_subagents_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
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
        tr_replace(
            super::strings::DESC_RUNNER_DISABLED,
            &[("{names}", format_disabled_names(&disabled_acp))],
        )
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
                Some(path) => tr_replace(super::strings::FORMAT_FOUND, &[("{path}", path.clone())]),
                None if agent.enabled => tr(super::strings::STATE_NOT_FOUND_ALERT),
                None => tr(super::strings::STATE_NOT_FOUND),
            };
            let source = source_of(snapshot, &format!("subagents.external.{}.enabled", agent.name));
            let meta = source
                .map(|scope| tr_replace(super::strings::FORMAT_META_SCOPE, &[("{status}", binary_status.clone()), ("{scope}", scope.as_str().to_owned())]))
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
                &[("{name}", name.clone()), ("{field}", "enabled".to_owned())],
            ),
            &tr(super::strings::DESC_EXTERNAL_ENABLED),
        ));
        items.push(text_item(
            snapshot,
            &cmd_key,
            &tr_replace(
                super::strings::LABEL_EXTERNAL_FIELD,
                &[("{name}", name.clone()), ("{field}", "command".to_owned())],
            ),
            &tr(super::strings::DESC_EXTERNAL_COMMAND),
        ));
        items.push(text_item(
            snapshot,
            &args_key,
            &tr_replace(
                super::strings::LABEL_EXTERNAL_FIELD,
                &[("{name}", name.clone()), ("{field}", "args".to_owned())],
            ),
            &tr(super::strings::DESC_EXTERNAL_ARGS),
        ));
        items.push(text_item(
            snapshot,
            &env_key,
            &tr_replace(
                super::strings::LABEL_EXTERNAL_FIELD,
                &[("{name}", name.clone()), ("{field}", "env".to_owned())],
            ),
            &tr(super::strings::DESC_EXTERNAL_ENV),
        ));
        items.push(text_item(
            snapshot,
            &desc_key,
            &tr_replace(
                super::strings::LABEL_EXTERNAL_FIELD,
                &[("{name}", name.clone()), ("{field}", "description".to_owned())],
            ),
            &tr(super::strings::DESC_EXTERNAL_DESCRIPTION),
        ));
        items.push(ConfigItem {
            label: tr_replace(super::strings::LABEL_REMOVE_EXTERNAL, &[("{name}", name.clone())]),
            value: cmd_val,
            source: None,
            inherited: false,
            prefix: None,
            meta: None,
            warning: false,
            description: tr_replace(
                super::strings::DESC_REMOVE_EXTERNAL,
                &[("{name}", name.clone())],
            ),
            reset_key: None,
            action: ConfigItemAction::RemoveExternalAgent { name: name.clone() },
            space_action: None,
        });
    }
    items
}

fn build_dynamic_workflows_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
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
    items.push(section_header(&tr(super::strings::SECTION_AVAILABLE_SCRIPTS)));
    if snapshot.workflows.is_empty() {
        items.push(info_item(
            &tr(super::strings::LABEL_AVAILABLE_SCRIPTS),
            &tr(super::strings::STATE_NONE_FOUND),
            &tr(super::strings::DESC_NO_SCRIPTS),
        ));
    } else {
        for file in &snapshot.workflows {
            items.push(info_item(
                &tr_replace(super::strings::LABEL_SCRIPT, &[("{name}", file.name.clone())]),
                file.origin.as_str(),
                &tr_replace(
                    super::strings::DESC_SCRIPT_RUN,
                    &[
                        ("{path}", file.path.display().to_string()),
                        ("{name}", file.name.clone()),
                    ],
                ),
            ));
        }
    }
    items
}

fn build_research_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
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
                    mode_note.to_owned()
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
                    mode_note.to_owned()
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

fn build_extensions_index(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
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
            tr_replace(super::strings::DESC_OPEN_EXTENSION, &[("{name}", ext.name.clone())])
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
        Some(path) => tr_replace(super::strings::FORMAT_FOUND, &[("{path}", path.clone())]),
        None if acp.enabled => tr(super::strings::STATE_NOT_FOUND_ALERT),
        None => tr(super::strings::STATE_NOT_FOUND),
    };
    let enabled_key = format!("subagents.external.{}.enabled", acp.name);
    let meta = source_of(snapshot, &enabled_key)
        .map(|scope| tr_replace(super::strings::FORMAT_META_SCOPE, &[("{status}", binary_status.clone()), ("{scope}", scope.as_str().to_owned())]))
        .unwrap_or(binary_status);
    let desc = if acp.enabled && acp.found_path.is_none() {
        let hint = acp
            .install_hint
            .clone()
            .unwrap_or_else(|| tr(super::strings::INSTALL_BINARY_PATH));
        tr_replace(
            super::strings::WARN_AGENT_MISSING_DETAILS,
            &[
                ("{name}", acp.name.clone()),
                ("{command}", acp.command.clone()),
                ("{hint}", hint),
            ],
        )
    } else {
        tr_replace(
            super::strings::DESC_AGENT_ENABLE,
            &[("{name}", acp.name.clone())],
        )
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

fn build_diagnostics_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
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
                tr_replace(super::strings::FORMAT_GRANTS, &[("{mode}", mode), ("{count}", grants.to_string())])
            }
        }
        ConfigPageId::Appearance => {
            let theme = value_of(snapshot, "theme");
            let alerts = if value_of(snapshot, "notifications.enabled") == "true" {
                &tr(super::strings::STATE_ALERTS_ON)
            } else {
                &tr(super::strings::STATE_ALERTS_OFF)
            };
            tr_replace(super::strings::FORMAT_THEME_ALERTS, &[("{theme}", theme), ("{alerts}", alerts.to_string())])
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
            let count = snapshot.workflows.len();
            tr_replace(super::strings::FORMAT_SCRIPTS, &[("{count}", count.to_string())])
        }
        ConfigPageId::Research => {
            let depth = value_of(snapshot, "research.default_depth");
            let tools = snapshot.search_tools.len() + snapshot.fetch_tools.len();
            tr_replace(super::strings::FORMAT_WEB_TOOLS, &[("{depth}", depth), ("{count}", tools.to_string())])
        }
        ConfigPageId::Extensions => tr_replace(super::strings::FORMAT_INSTALLED, &[("{count}", snapshot.extensions.len().to_string())]),
        ConfigPageId::Diagnostics => tr(super::strings::STATE_DEBUG_RAW),
    }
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
        [one] => tr_replace(super::strings::FORMAT_DISABLED_ONE, &[("{name}", one.clone())]),
        [first, second] => tr_replace(super::strings::FORMAT_DISABLED_TWO, &[("{first}", first.clone()), ("{second}", second.clone())]),
        _ => {
            let head = &names[..names.len() - 1];
            let last = &names[names.len() - 1];
            tr_replace(super::strings::FORMAT_DISABLED_MANY, &[("{names}", head.join(", ")), ("{last}", last.clone())])
        }
    }
}

fn acp_toggle_description(agent: &AcpAgentSummary) -> String {
    if agent.enabled && agent.found_path.is_none() {
        let hint = agent
            .install_hint
            .clone()
            .unwrap_or_else(|| tr(super::strings::INSTALL_BINARY_AVAILABLE));
        return tr_replace(
            super::strings::WARN_AGENT_MISSING,
            &[
                ("{name}", agent.name.clone()),
                ("{command}", agent.command.clone()),
                ("{hint}", hint),
            ],
        );
    }
    tr(super::strings::DESC_AGENT_ENABLE_GENERIC)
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
            return tr(super::strings::STATE_OFF).to_owned();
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

fn find_row<'a>(snapshot: &'a ConfigSnapshot, key: &str) -> Option<&'a KeyRow> {
    snapshot.keys.iter().find(|row| row.name == key)
}

fn value_of(snapshot: &ConfigSnapshot, key: &str) -> String {
    find_row(snapshot, key)
        .map(|row| row.value.clone())
        .unwrap_or_default()
}

fn source_of(snapshot: &ConfigSnapshot, key: &str) -> Option<WriteScope> {
    find_row(snapshot, key).and_then(|row| row.source)
}

fn display_or_unset(value: String) -> String {
    if value.trim().is_empty() {
        tr(super::strings::STATE_UNSET)
    } else {
        value
    }
}

fn section_header(title: &str) -> ConfigItem {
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

fn bool_item(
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

fn choice_item(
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

fn choice_item_with_options(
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

fn text_item(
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

fn info_item(label: &str, value: &str, description: &str) -> ConfigItem {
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

pub fn parse_csv(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}
