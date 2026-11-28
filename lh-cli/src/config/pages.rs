use lh_core::{ThinkingValue, WriteScope, infer_thinking, select_level};

use super::{
    extension_view::{AcpAgentSummary, ConfigSnapshot, ExtensionSummary},
    grants::GrantEntry,
    surface::KeyRow,
};
use crate::{
    models::{ModelSlot, effort_label, resolve_slot, short_model_name},
    ui::glyphs,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigPageGroup {
    Core,
    Automation,
    Workspace,
}

impl ConfigPageGroup {
    pub const ALL: &'static [ConfigPageGroup] =
        &[Self::Core, Self::Automation, Self::Workspace];

    pub fn title(self) -> &'static str {
        match self {
            Self::Core => "CORE",
            Self::Automation => "AUTOMATION",
            Self::Workspace => "WORKSPACE",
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

    pub fn title(self) -> &'static str {
        match self {
            Self::Models => "Models",
            Self::Approvals => "Approvals",
            Self::Editing => "Editing",
            Self::Subagents => "Subagents",
            Self::DynamicWorkflows => "Workflows",
            Self::Research => "Research",
            Self::Extensions => "Extensions",
            Self::Appearance => "Appearance",
            Self::Diagnostics => "Diagnostics",
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            Self::Models => "Model + effort cascade and provider connections",
            Self::Approvals => "Permission mode, saved grants, trust",
            Self::Editing => "File editing mode",
            Self::Subagents => "General subagent, backend runner, external ACP agents",
            Self::DynamicWorkflows => "Default workflow runner and discovered Lua scripts",
            Self::Research => "Search and fetch tools, depth, parallelism",
            Self::Extensions => "Providers, tools, ACP agents, and extension settings",
            Self::Appearance => "Color theme, unfocused alerts, keymap overrides",
            Self::Diagnostics => "Session debug log rotation, raw custom config keys",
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
    AddExternalAgent,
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
    pub prefix: Option<&'static str>,
    pub meta: Option<String>,
    pub warning: bool,
    pub description: String,
    pub reset_key: Option<String>,
    pub action: ConfigItemAction,
    pub space_action: Option<ConfigItemAction>,
    pub search_blob: String,
}

impl ConfigItem {
    pub fn is_section_header(&self) -> bool {
        matches!(self.action, ConfigItemAction::SectionHeader)
    }

    pub fn is_searchable(&self) -> bool {
        !matches!(
            self.action,
            ConfigItemAction::InfoOnly | ConfigItemAction::SectionHeader
        )
    }

    pub fn display_row(&self) -> String {
        let prefix = self.prefix.unwrap_or("");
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
        items.push(section_header(group.title()));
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
                search_blob: format!("{} {}", page.title(), page.summary()).to_ascii_lowercase(),
            });
        }
    }
    items
}

pub fn build_global_search_items(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let mut items = Vec::new();
    for &page in ConfigPageId::ALL {
        if page == ConfigPageId::Extensions {
            for ext in &snapshot.extensions {
                for mut item in build_extension_items(ext, snapshot) {
                    if item.is_searchable() {
                        item.label = format!("Extensions › {} › {}", ext.name, item.label);
                        item.search_blob = format!(
                            "{} {} {}",
                            item.label, item.description, item.search_blob
                        )
                        .to_ascii_lowercase();
                        items.push(item);
                    }
                }
            }
            continue;
        }
        for mut item in build_page_items(page, snapshot) {
            if item.is_searchable() {
                item.label = format!("{} › {}", page.title(), item.label);
                item.search_blob = format!(
                    "{} {} {}",
                    item.label, item.description, item.search_blob
                )
                .to_ascii_lowercase();
                items.push(item);
            }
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
    let mut items = Vec::new();
    for &slot in ModelSlot::ALL {
        let resolved = resolve_slot(slot, &snapshot.keys);
        let value = match &resolved.model {
            Some(model_ref) => {
                let short = short_model_name(model_ref);
                let effort = resolved_effort_label(snapshot, model_ref, resolved.effort);
                let pad_col: usize = if resolved.inherited { 18 } else { 20 };
                let clipped = clip_chars(&short, pad_col.saturating_sub(1));
                format!("{clipped:<pad_col$} {effort}")
            }
            None => "(unset)".to_owned(),
        };
        let meta = if resolved.inherited {
            Some("inherited".to_owned())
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
            prefix: Some(slot.tree_prefix()),
            meta,
            warning: false,
            description: slot.description().to_owned(),
            reset_key,
            action: ConfigItemAction::PickModelSlot(slot),
            space_action: None,
            search_blob: format!(
                "{} {} {} model effort",
                slot.label(),
                slot.model_key(),
                slot.effort_key()
            )
            .to_ascii_lowercase(),
        });
    }
    items.push(section_header("PROVIDERS"));
    items.push(ConfigItem {
        label: "+ Connect or add provider".to_owned(),
        value: String::new(),
        source: None,
        inherited: false,
        prefix: None,
        meta: None,
        warning: false,
        description: "Connect an existing provider with an API key or subscription, or create a custom provider extension.".to_owned(),
        reset_key: None,
        action: ConfigItemAction::ConnectProvider,
        space_action: None,
        search_blob: "connect add provider login api key custom".to_owned(),
    });
    items
}

fn build_editing_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let mode = value_of(snapshot, "edit.mode");
    let desc = if mode == "lazy" {
        "exact = verbatim match; hashline = line-hash anchored; search_replace = search/replace blocks; patch = unified diff; lazy = fast apply model merges partial edits. Configure the lazy apply model and effort in Config › Models."
    } else {
        "exact = full verbatim match; hashline = line-hash anchored; search_replace = search/replace blocks; patch = unified diff; lazy = fast apply model (configured in Config › Models)."
    };
    vec![
        section_header("MODE"),
        choice_item(snapshot, "edit.mode", "Editing mode", desc),
    ]
}

fn build_approvals_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let mode = value_of(snapshot, "approval.mode");
    let is_yolo = mode == "yolo";
    let mode_desc = if is_yolo {
        "yolo runs every command and file mutation without asking. Reviewer model and effort for auto modes live in Config › Models."
    } else {
        "manual asks every mutation; allow_edits auto-allows file edits; auto uses a reviewer model (configured in Config › Models); yolo runs unchecked."
    };
    let mut mode_item = choice_item(snapshot, "approval.mode", "Permission mode", mode_desc);
    mode_item.warning = is_yolo;

    let mut items = vec![
        section_header("POLICY"),
        mode_item,
        section_header("SAVED GRANTS"),
    ];
    if snapshot.grants.is_empty() {
        items.push(info_item(
            "Saved grants, trust",
            "none",
            "No persistent command, path, egress, or project-extension trust grants are stored.",
        ));
    } else {
        for grant in &snapshot.grants {
            let scope = super::grants::scope_label(grant.scope);
            items.push(ConfigItem {
                label: format!("Revoke [{scope}] {}", grant.label),
                value: "revoke".to_owned(),
                source: None,
                inherited: false,
                prefix: None,
                meta: Some(scope.to_owned()),
                warning: false,
                description: "Remove this stored permission or project-extension trust grant."
                    .to_owned(),
                reset_key: None,
                action: ConfigItemAction::RevokeGrant(grant.clone()),
                space_action: None,
                search_blob: format!("grant revoke trust {scope} {}", grant.label)
                    .to_ascii_lowercase(),
            });
        }
    }
    items
}

fn build_appearance_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    vec![
        section_header("THEME"),
        choice_item(
            snapshot,
            "theme",
            "Color theme",
            "'auto' inherits your terminal background; or pick a built-in/custom theme.",
        ),
        section_header("TERMINAL"),
        bool_item(
            snapshot,
            "notifications.enabled",
            "Unfocused alerts",
            "Send a terminal bell and OSC 9 desktop alert when a turn finishes or approval is needed while this terminal is unfocused.",
        ),
        text_item(
            snapshot,
            "keymap.overrides",
            "Keymap overrides",
            "Optional JSON map of TUI action names to key bindings (for example {\"submit\":\"ctrl+enter\"}).",
        ),
    ]
}

pub fn build_extension_items(
    ext: &ExtensionSummary,
    snapshot: &ConfigSnapshot,
) -> Vec<ConfigItem> {
    let mut items = vec![section_header("DETAILS")];
    let desc = ext
        .description
        .as_deref()
        .unwrap_or("Installed Lua extension");
    items.push(info_item(
        "Overview",
        &format!("v{} · {}", ext.version, ext.source_label),
        &format!("{desc} — {}", ext.directory),
    ));

    if let Some(acp) = &ext.acp_agent {
        let (binary_val, binary_desc, warn) = match &acp.found_path {
            Some(path) => (
                format!("found {path}"),
                format!("Executable `{}` resolved at {path}.", acp.command),
                false,
            ),
            None => {
                let hint = acp
                    .install_hint
                    .as_deref()
                    .unwrap_or("Install the agent binary so it is available on PATH.");
                (
                    "! not found".to_owned(),
                    format!("Command `{}` was not found on PATH. {hint}", acp.command),
                    true,
                )
            }
        };
        let mut binary_item = info_item("Binary", &binary_val, &binary_desc);
        binary_item.warning = warn;
        items.push(binary_item);
    }

    if let Some(provider_id) = &ext.provider_id {
        let fmt = ext.provider_format.as_deref().unwrap_or("unknown");
        let url = ext.provider_base_url.as_deref().unwrap_or("");
        items.push(info_item(
            "Provider",
            &format!("{provider_id} ({fmt})"),
            &format!("Base URL: {url}. Configure credentials with /connect."),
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
            "Registered tools",
            &names,
            "Tools registered by this extension when loaded into a session.",
        ));
    }

    items.push(section_header("SETTINGS"));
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
            "Executable name or path launched over ACP stdio.",
        ));
        items.push(text_item(
            snapshot,
            &format!("subagents.external.{name}.args"),
            "args",
            "JSON array of CLI arguments passed to this external ACP agent.",
        ));
        items.push(text_item(
            snapshot,
            &format!("subagents.external.{name}.description"),
            "description",
            "Short summary shown in the subagent catalog.",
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
            "Settings",
            "no configurable keys",
            "This extension declares no [[config]] settings in extension.toml.",
        ));
    }
    items
}

fn build_subagents_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let acp_agents = effective_acp_agents(snapshot);
    let custom_agents = custom_external_agent_names(snapshot, &acp_agents);

    let mut runner_options = vec!["lh".to_owned()];
    let mut disabled_acp = Vec::new();
    for agent in &acp_agents {
        if agent.enabled {
            if !runner_options.iter().any(|existing| existing == &agent.name) {
                runner_options.push(agent.name.clone());
            }
        } else {
            disabled_acp.push(agent.name.clone());
        }
    }
    for name in &custom_agents {
        if !runner_options.iter().any(|existing| existing == name) {
            runner_options.push(name.clone());
        }
    }

    let runner_desc = if disabled_acp.is_empty() {
        "Default runner for delegated subtasks ('lh' built-in or an enabled ACP agent). Subagent models and efforts live in Config › Models.".to_owned()
    } else {
        format!(
            "{} off — enable them in Extensions or below. Subagent models and efforts live in Config › Models.",
            format_disabled_names(&disabled_acp)
        )
    };

    let mut items = vec![
        section_header("DEFAULTS"),
        bool_item(
            snapshot,
            "subagents.general.enabled",
            "General subagent",
            "Allow delegating full-tool write-capable tasks to the built-in 'general' subagent.",
        ),
        choice_item_with_options(
            snapshot,
            "subagents.backend",
            "Backend",
            &runner_desc,
            runner_options,
        ),
        section_header("AGENTS · ACP"),
    ];

    if acp_agents.is_empty() {
        items.push(info_item(
            "Official ACP agents",
            "none installed",
            "Install official ACP extensions (claude, codex, agy) or add a custom external ACP subagent below.",
        ));
    } else {
        for agent in &acp_agents {
            let glyph = if agent.enabled {
                glyphs::ON
            } else {
                glyphs::OFF
            };
            let meta = match &agent.found_path {
                Some(path) => format!("found {path}"),
                None if agent.enabled => "! not found".to_owned(),
                None => "not found".to_owned(),
            };
            items.push(ConfigItem {
                label: format!("{glyph} {}", agent.name),
                value: agent.description.clone(),
                source: source_of(snapshot, &format!("subagents.external.{}.enabled", agent.name)),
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
                search_blob: format!("acp agent {} {}", agent.name, agent.description)
                    .to_ascii_lowercase(),
            });
        }
    }

    items.push(section_header("CUSTOM EXTERNAL ACP"));
    items.push(ConfigItem {
        label: "+ Add external ACP subagent".to_owned(),
        value: String::new(),
        source: None,
        inherited: false,
        prefix: None,
        meta: None,
        warning: false,
        description: "Interactively register a custom external ACP coding harness as a delegated subagent."
            .to_owned(),
        reset_key: None,
        action: ConfigItemAction::AddExternalAgent,
        space_action: None,
        search_blob: "add external acp subagent harness command".to_owned(),
    });

    for name in &custom_agents {
        let cmd_key = format!("subagents.external.{name}.command");
        let args_key = format!("subagents.external.{name}.args");
        let env_key = format!("subagents.external.{name}.env");
        let desc_key = format!("subagents.external.{name}.description");
        let cmd_val = value_of(snapshot, &cmd_key);
        items.push(text_item(
            snapshot,
            &cmd_key,
            &format!("External '{name}' · command"),
            "Executable path or binary name launched over ACP stdio.",
        ));
        items.push(text_item(
            snapshot,
            &args_key,
            &format!("External '{name}' · args"),
            "JSON array of CLI arguments passed to this external ACP harness.",
        ));
        items.push(text_item(
            snapshot,
            &env_key,
            &format!("External '{name}' · env"),
            "Optional JSON object of extra environment variables for this external ACP harness.",
        ));
        items.push(text_item(
            snapshot,
            &desc_key,
            &format!("External '{name}' · description"),
            "Short summary shown to the parent model in the subagent catalog.",
        ));
        items.push(ConfigItem {
            label: format!("Remove external '{name}'"),
            value: cmd_val,
            source: None,
            inherited: false,
            prefix: None,
            meta: None,
            warning: false,
            description: format!(
                "Reset all subagents.external.{name}.* keys in the active save scope."
            ),
            reset_key: None,
            action: ConfigItemAction::RemoveExternalAgent { name: name.clone() },
            space_action: None,
            search_blob: format!("remove delete external acp subagent {name}")
                .to_ascii_lowercase(),
        });
    }
    items
}

fn build_dynamic_workflows_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let acp_agents = effective_acp_agents(snapshot);
    let custom_agents = custom_external_agent_names(snapshot, &acp_agents);

    let mut runner_options = vec!["lh".to_owned()];
    for agent in &acp_agents {
        if agent.enabled && !runner_options.iter().any(|existing| existing == &agent.name) {
            runner_options.push(agent.name.clone());
        }
    }
    for name in &custom_agents {
        if !runner_options.iter().any(|existing| existing == name) {
            runner_options.push(name.clone());
        }
    }

    let mut items = vec![
        section_header("DEFAULTS"),
        choice_item_with_options(
            snapshot,
            "dynamic_workflows.backend",
            "Default workflow runner",
            "Runner for child steps inside dynamic Lua workflows ('lh' or an enabled ACP agent; inherits subagents default if unset). Workflow model and effort live in Config › Models.",
            runner_options,
        ),
        section_header("AVAILABLE SCRIPTS"),
    ];
    if snapshot.workflows.is_empty() {
        items.push(info_item(
            "Available scripts",
            "none found",
            "Place .lua dynamic workflow scripts in ~/.local/share/lh/workflows/ or .agents/workflows/ and launch via /dynamic-workflow.",
        ));
    } else {
        for file in &snapshot.workflows {
            items.push(info_item(
                &format!("Script · {}", file.name),
                file.origin.as_str(),
                &format!(
                    "{} — run with /dynamic-workflow {}",
                    file.path.display(),
                    file.name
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
        section_header("DEFAULTS"),
        choice_item(
            snapshot,
            "research.default_depth",
            "Default depth",
            "quick = fast scan; standard = balanced multi-round; deep = thorough evidence gathering. Research model and effort live in Config › Models.",
        ),
        bool_item(
            snapshot,
            "research.parallel",
            "Parallel gathering",
            "Run multiple search/fetch calls concurrently during research passes. Research model and effort live in Config › Models.",
        ),
        section_header("SEARCH TOOLS"),
    ];

    if snapshot.search_tools.is_empty() {
        items.push(info_item(
            "Available search tools",
            "none installed",
            "Install web_search (`lh install official:web_search`) or another search extension to enable web search in research.",
        ));
    } else {
        for tool in &snapshot.search_tools {
            let enabled = active_search.is_empty() || active_search.iter().any(|t| t == tool);
            let mode_note = if active_search.is_empty() {
                "auto"
            } else if enabled {
                "on"
            } else {
                "off"
            };
            items.push(ConfigItem {
                label: format!(
                    "{} {tool}",
                    if enabled { glyphs::ON } else { glyphs::OFF }
                ),
                value: mode_note.to_owned(),
                source: source_of(snapshot, "research.search_tools"),
                inherited: false,
                prefix: None,
                meta: source_of(snapshot, "research.search_tools").map(|s| s.as_str().to_owned()),
                warning: false,
                description: "Press Enter to toggle whether this search tool is included in research.search_tools."
                    .to_owned(),
                reset_key: Some("research.search_tools".to_owned()),
                action: ConfigItemAction::ToggleToolInList {
                    key: "research.search_tools".to_owned(),
                    tool_name: tool.clone(),
                    enabled,
                },
                space_action: None,
                search_blob: format!("research search tool {tool}").to_ascii_lowercase(),
            });
        }
    }
    items.push(text_item(
        snapshot,
        "research.search_tools",
        "Custom search CSV",
        "Override comma-separated search tool names directly (empty = auto-discover all web_search tools).",
    ));

    items.push(section_header("FETCH TOOLS"));
    if snapshot.fetch_tools.is_empty() {
        items.push(info_item(
            "Available fetch tools",
            "none installed",
            "Install web_fetch (`lh install official:web_fetch`) or another fetch extension to read pages in research.",
        ));
    } else {
        for tool in &snapshot.fetch_tools {
            let enabled = active_fetch.is_empty() || active_fetch.iter().any(|t| t == tool);
            let mode_note = if active_fetch.is_empty() {
                "auto"
            } else if enabled {
                "on"
            } else {
                "off"
            };
            items.push(ConfigItem {
                label: format!(
                    "{} {tool}",
                    if enabled { glyphs::ON } else { glyphs::OFF }
                ),
                value: mode_note.to_owned(),
                source: source_of(snapshot, "research.fetch_tools"),
                inherited: false,
                prefix: None,
                meta: source_of(snapshot, "research.fetch_tools").map(|s| s.as_str().to_owned()),
                warning: false,
                description: "Press Enter to toggle whether this fetch tool is included in research.fetch_tools."
                    .to_owned(),
                reset_key: Some("research.fetch_tools".to_owned()),
                action: ConfigItemAction::ToggleToolInList {
                    key: "research.fetch_tools".to_owned(),
                    tool_name: tool.clone(),
                    enabled,
                },
                space_action: None,
                search_blob: format!("research fetch tool {tool}").to_ascii_lowercase(),
            });
        }
    }
    items.push(text_item(
        snapshot,
        "research.fetch_tools",
        "Custom fetch CSV",
        "Override comma-separated fetch tool names directly (empty = auto-discover all web_fetch tools).",
    ));
    items
}

fn build_extensions_index(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    if snapshot.extensions.is_empty() {
        return vec![info_item(
            "No extensions installed",
            "",
            "Run `lh install official` or use /connect to add a custom provider extension.",
        )];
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

    let mut items = Vec::new();
    if !providers.is_empty() {
        items.push(section_header("PROVIDERS"));
        for ext in providers {
            items.push(extension_row(ext));
        }
    }
    if !tools.is_empty() {
        items.push(section_header("TOOLS"));
        for ext in tools {
            items.push(extension_row(ext));
        }
    }
    if !acp.is_empty() {
        items.push(section_header("AGENTS · ACP (OFF BY DEFAULT)"));
        for ext in acp {
            items.push(acp_extension_row(ext));
        }
    }
    if !other.is_empty() {
        items.push(section_header("OTHER"));
        for ext in other {
            items.push(extension_row(ext));
        }
    }
    items
}

fn extension_row(ext: &ExtensionSummary) -> ConfigItem {
    let value = ext
        .description
        .as_deref()
        .unwrap_or("extension")
        .to_owned();
    ConfigItem {
        label: format!("{} {}", glyphs::ON, ext.name),
        value: value.clone(),
        source: None,
        inherited: false,
        prefix: None,
        meta: Some(ext.source_label.clone()),
        warning: false,
        description: if value.is_empty() {
            format!("Open settings and details for {}.", ext.name)
        } else {
            value
        },
        reset_key: None,
        action: ConfigItemAction::OpenExtension(ext.name.clone()),
        space_action: None,
        search_blob: format!("extension {} {}", ext.name, ext.source_label).to_ascii_lowercase(),
    }
}

fn acp_extension_row(ext: &ExtensionSummary) -> ConfigItem {
    let Some(acp) = &ext.acp_agent else {
        return extension_row(ext);
    };
    let glyph = if acp.enabled {
        glyphs::ON
    } else {
        glyphs::OFF
    };
    let meta = match &acp.found_path {
        Some(path) => format!("found {path}"),
        None if acp.enabled => "! not found".to_owned(),
        None => "not found".to_owned(),
    };
    let desc = if acp.enabled && acp.found_path.is_none() {
        let hint = acp
            .install_hint
            .as_deref()
            .unwrap_or("Install the binary on PATH.");
        format!(
            "{} is enabled, but `{}` was not found on PATH. Press enter for details: {hint}",
            acp.name, acp.command
        )
    } else {
        format!(
            "Enabling {} makes it available as a subagent backend in Subagents. lh starts it only when a subtask uses it.",
            acp.name
        )
    };
    ConfigItem {
        label: format!("{glyph} {}", ext.name),
        value: acp.description.clone(),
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
        search_blob: format!("extension acp agent {} {}", ext.name, acp.description)
            .to_ascii_lowercase(),
    }
}

fn build_diagnostics_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let mut items = vec![
        section_header("DEBUG LOG"),
        text_item(
            snapshot,
            "debug_log.max_bytes",
            "Max bytes per file",
            "Per-session debug.jsonl rotation size threshold in bytes.",
        ),
        text_item(
            snapshot,
            "debug_log.max_files",
            "Max rotated files",
            "Number of rotated debug.jsonl files retained per session.",
        ),
        section_header("CUSTOM KEYS"),
    ];
    for row in &snapshot.keys {
        if row.name.starts_with("ext.") && !is_declared_extension_key(snapshot, &row.name) {
            items.push(text_item(
                snapshot,
                &row.name,
                &row.name,
                "Stored extension config override.",
            ));
        }
    }
    items.push(ConfigItem {
        label: "+ Set raw config key".to_owned(),
        value: String::new(),
        source: None,
        inherited: false,
        prefix: None,
        meta: None,
        warning: false,
        description: "Set any registered configuration key by exact name.".to_owned(),
        reset_key: None,
        action: ConfigItemAction::AddCustomKey,
        space_action: None,
        search_blob: "add custom raw config key".to_owned(),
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
                "(unset)".to_owned()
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
                format!("{mode} · {grants} grant(s)")
            }
        }
        ConfigPageId::Appearance => {
            let theme = value_of(snapshot, "theme");
            let alerts = if value_of(snapshot, "notifications.enabled") == "true" {
                "alerts on"
            } else {
                "alerts off"
            };
            format!("{theme} · {alerts}")
        }
        ConfigPageId::Subagents => {
            let runner_raw = value_of(snapshot, "subagents.backend");
            if runner_raw.is_empty() || runner_raw == "lh" {
                "built-in".to_owned()
            } else {
                runner_raw
            }
        }
        ConfigPageId::DynamicWorkflows => {
            let count = snapshot.workflows.len();
            format!("{count} script(s)")
        }
        ConfigPageId::Research => {
            let depth = value_of(snapshot, "research.default_depth");
            let tools = snapshot.search_tools.len() + snapshot.fetch_tools.len();
            format!("{depth} · {tools} web tool(s)")
        }
        ConfigPageId::Extensions => format!("{} installed", snapshot.extensions.len()),
        ConfigPageId::Diagnostics => "debug log, raw keys".to_owned(),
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

fn format_disabled_names(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => format!("{one} is"),
        [first, second] => format!("{first} and {second} are"),
        _ => {
            let head = &names[..names.len() - 1];
            let last = &names[names.len() - 1];
            format!("{}, and {last} are", head.join(", "))
        }
    }
}

fn acp_toggle_description(agent: &AcpAgentSummary) -> String {
    if agent.enabled && agent.found_path.is_none() {
        let hint = agent
            .install_hint
            .as_deref()
            .unwrap_or("Install the binary so it is available on PATH.");
        return format!(
            "{} is enabled, but `{}` was not found on PATH. {hint}",
            agent.name, agent.command
        );
    }
    "Enabling an agent adds it as a subagent backend. lh starts the binary only when a subtask uses it.".to_owned()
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
            return "off".to_owned();
        }
        if let Some(index) = select_level(thinking, &levels)
            && let Some(level) = levels.get(index)
        {
            return level.clone();
        }
    }
    effort_label(effort).to_owned()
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
        "(unset)".to_owned()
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
        search_blob: String::new(),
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
            format!("{}  on", glyphs::ON)
        } else {
            format!("{}  off", glyphs::OFF)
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
        search_blob: format!("{key} {label} {description}").to_ascii_lowercase(),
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
        search_blob: format!("{key} {label} {description}").to_ascii_lowercase(),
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
        search_blob: format!("{key} {label} {description}").to_ascii_lowercase(),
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
        search_blob: format!("{label} {value} {description}").to_ascii_lowercase(),
    }
}

pub fn parse_csv(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}
