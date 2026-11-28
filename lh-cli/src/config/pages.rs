use lh_core::WriteScope;

use super::{
    extension_view::{ConfigSnapshot, ExtensionSummary},
    grants::GrantEntry,
    surface::KeyRow,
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
    Reasoning,
    Editing,
    Approvals,
    Subagents,
    DynamicWorkflows,
    Research,
    Appearance,
    Extensions,
    Diagnostics,
}

impl ConfigPageId {
    pub const ALL: &'static [ConfigPageId] = &[
        ConfigPageId::Models,
        ConfigPageId::Reasoning,
        ConfigPageId::Editing,
        ConfigPageId::Approvals,
        ConfigPageId::Subagents,
        ConfigPageId::DynamicWorkflows,
        ConfigPageId::Research,
        ConfigPageId::Appearance,
        ConfigPageId::Extensions,
        ConfigPageId::Diagnostics,
    ];

    pub fn group(self) -> ConfigPageGroup {
        match self {
            Self::Models | Self::Reasoning | Self::Editing | Self::Approvals => {
                ConfigPageGroup::Core
            }
            Self::Subagents | Self::DynamicWorkflows | Self::Research => {
                ConfigPageGroup::Automation
            }
            Self::Appearance | Self::Extensions | Self::Diagnostics => ConfigPageGroup::Workspace,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Models => "Models",
            Self::Reasoning => "Reasoning",
            Self::Editing => "Editing",
            Self::Approvals => "Approvals",
            Self::Subagents => "Subagents",
            Self::DynamicWorkflows => "Dynamic Workflows",
            Self::Research => "Research",
            Self::Appearance => "Appearance",
            Self::Extensions => "Extensions",
            Self::Diagnostics => "Diagnostics",
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            Self::Models => "Active session model, provider connections, custom providers",
            Self::Reasoning => "Session and auto-reviewer reasoning effort (0-1)",
            Self::Editing => "File editing mode and optional lazy-edit apply model",
            Self::Approvals => "Permission mode, reviewer model, saved grants, trust",
            Self::Subagents => "Default runner, built-in agents, external ACP harnesses",
            Self::DynamicWorkflows => {
                "Default runner, default model, discovered Lua workflow scripts"
            }
            Self::Research => "Search and fetch tools, default depth, parallelism, model",
            Self::Appearance => "Color theme, unfocused terminal alerts, keymap overrides",
            Self::Extensions => "Per-extension settings, providers, tools, capabilities",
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
    PickChoice { key: String, label: String, options: Vec<String> },
    PickModel { key: String, label: String },
    EditEffort { key: String, label: String, model_key: &'static str },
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
    pub description: String,
    pub reset_key: Option<String>,
    pub action: ConfigItemAction,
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
        let scope = self
            .source
            .map(|s| format!(" ({})", s.as_str()))
            .unwrap_or_default();
        if self.value.is_empty() {
            format!("{}{scope}", self.label)
        } else {
            format!("{}: {}{scope}", self.label, self.value)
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
                description: page.summary().to_owned(),
                reset_key: None,
                action: ConfigItemAction::OpenPage(page),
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
        ConfigPageId::Reasoning => build_reasoning_page(snapshot),
        ConfigPageId::Editing => build_editing_page(snapshot),
        ConfigPageId::Approvals => build_approvals_page(snapshot),
        ConfigPageId::Appearance => build_appearance_page(snapshot),
        ConfigPageId::Subagents => build_subagents_page(snapshot),
        ConfigPageId::DynamicWorkflows => build_dynamic_workflows_page(snapshot),
        ConfigPageId::Research => build_research_page(snapshot),
        ConfigPageId::Extensions => build_extensions_index(snapshot),
        ConfigPageId::Diagnostics => build_diagnostics_page(snapshot),
    }
}

fn build_models_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    vec![
        section_header("SESSION MODEL"),
        model_item(
            snapshot,
            "model",
            "Active model",
            "Default model for new and active sessions (fuzzy-searchable across connected providers).",
        ),
        section_header("PROVIDERS"),
        ConfigItem {
            label: "+ Connect or add provider".to_owned(),
            value: String::new(),
            source: None,
            description: "Connect an existing provider with an API key or subscription, or create a new custom provider extension.".to_owned(),
            reset_key: None,
            action: ConfigItemAction::ConnectProvider,
            search_blob: "connect add provider login api key custom".to_owned(),
        },
    ]
}

fn build_reasoning_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    vec![
        section_header("SESSION"),
        effort_item(
            snapshot,
            "thinking",
            "Session reasoning effort",
            "0 = off, closer to 1 = deeper reasoning; mapped automatically to the active model's supported effort levels.",
            "model",
        ),
        section_header("AUTO REVIEWER"),
        effort_item(
            snapshot,
            "approval.reviewer.effort",
            "Reviewer reasoning effort",
            "0 = off, closer to 1 = deeper reasoning for auto-mode safety reviews.",
            "approval.reviewer.model",
        ),
    ]
}

fn build_editing_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let mut items = vec![
        section_header("MODE"),
        choice_item(
            snapshot,
            "edit.mode",
            "Editing mode",
            "exact = full verbatim match; hashline = line-hash anchored; search_replace = search/replace blocks; patch = unified diff; lazy = fast apply model merges partial edits.",
        ),
    ];
    if value_of(snapshot, "edit.mode") == "lazy" {
        items.push(model_item(
            snapshot,
            "edit.apply_model",
            "Fast edit apply model",
            "Optional model used for lazy-edit application passes; leave unset to use the active session model.",
        ));
    }
    items
}

fn build_approvals_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let mut items = vec![
        section_header("POLICY"),
        choice_item(
            snapshot,
            "approval.mode",
            "Permission mode",
            "manual asks every mutation; allow_edits auto-allows file edits; auto uses a reviewer model; yolo runs unchecked.",
        ),
        model_item(
            snapshot,
            "approval.reviewer.model",
            "Auto-mode reviewer model",
            "Model that evaluates risky actions in auto and more_auto modes (fuzzy-searchable).",
        ),
        effort_item(
            snapshot,
            "approval.reviewer.effort",
            "Reviewer reasoning effort",
            "0 = off, closer to 1 = deeper reasoning for auto-mode safety reviews.",
            "approval.reviewer.model",
        ),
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
                value: "Enter to revoke".to_owned(),
                source: None,
                description: "Remove this stored permission or project-extension trust grant."
                    .to_owned(),
                reset_key: None,
                action: ConfigItemAction::RevokeGrant(grant.clone()),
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
            "Unfocused terminal alerts",
            "Send a terminal bell and OSC 9 desktop alert when a turn finishes or approval is needed while this terminal is unfocused.",
        ),
        text_item(
            snapshot,
            "keymap.overrides",
            "Keymap overrides (JSON)",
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
    if ext.config_keys.is_empty() {
        items.push(info_item(
            "Settings",
            "no configurable keys",
            "This extension declares no [[config]] settings in extension.toml.",
        ));
    } else {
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
    items
}

fn build_subagents_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let mut runner_options = vec!["lh".to_owned()];
    for name in &snapshot.external_agents {
        if !runner_options.iter().any(|existing| existing == name) {
            runner_options.push(name.clone());
        }
    }
    let runner_desc = if snapshot.external_agents.is_empty() {
        "Default runner for delegated subtasks ('lh' built-in subagents, or add an external ACP harness below)."
    } else {
        "Default runner for delegated subtasks: 'lh' built-in subagents or any configured external ACP harness."
    };

    let mut items = vec![
        section_header("DEFAULTS"),
        choice_item_with_options(
            snapshot,
            "subagents.backend",
            "Default delegation runner",
            runner_desc,
            runner_options,
        ),
        model_item(
            snapshot,
            "subagents.default_model",
            "Default subagent model",
            "Fallback model for built-in subagents when no per-agent model is set.",
        ),
        text_item(
            snapshot,
            "subagents.max_concurrent",
            "Max concurrent subagents",
            "Maximum number of child subagents allowed to run in parallel (default: 2).",
        ),
        section_header("BUILT-IN AGENTS"),
        model_item(
            snapshot,
            "subagents.models.explore",
            "Built-in 'explore' model",
            "Read-only codebase exploration subagent model (inherits default subagent model if unset).",
        ),
        bool_item(
            snapshot,
            "subagents.general.enabled",
            "Enable built-in 'general' subagent",
            "Allow delegating full-tool write-capable tasks to the built-in 'general' subagent.",
        ),
        model_item(
            snapshot,
            "subagents.models.general",
            "Built-in 'general' model",
            "Model for the write-capable 'general' subagent (inherits default subagent model if unset).",
        ),
        section_header("EXTERNAL ACP HARNESSES"),
        ConfigItem {
            label: "+ Add external ACP subagent".to_owned(),
            value: String::new(),
            source: None,
            description: "Interactively register an external ACP coding harness (such as claude-agent-acp or codex-acp) as a delegated subagent."
                .to_owned(),
            reset_key: None,
            action: ConfigItemAction::AddExternalAgent,
            search_blob: "add external acp subagent harness command".to_owned(),
        },
    ];

    for name in &snapshot.external_agents {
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
            description: format!(
                "Reset all subagents.external.{name}.* keys in the active save scope."
            ),
            reset_key: None,
            action: ConfigItemAction::RemoveExternalAgent { name: name.clone() },
            search_blob: format!("remove delete external acp subagent {name}")
                .to_ascii_lowercase(),
        });
    }
    items
}

fn build_dynamic_workflows_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let mut runner_options = vec!["lh".to_owned()];
    for name in &snapshot.external_agents {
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
            "Runner for child steps inside dynamic Lua workflows ('lh' or a configured external ACP harness; inherits subagents default if unset).",
            runner_options,
        ),
        model_item(
            snapshot,
            "dynamic_workflows.default_model",
            "Default workflow model",
            "Default model for child agents spawned by dynamic Lua workflows.",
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
            "Default research depth",
            "quick = fast scan; standard = balanced multi-round; deep = thorough evidence gathering.",
        ),
        bool_item(
            snapshot,
            "research.parallel",
            "Parallel source gathering",
            "Run multiple search/fetch calls concurrently during research passes.",
        ),
        model_item(
            snapshot,
            "research.model",
            "Research model",
            "Dedicated model for /research runs (inherits active session model when unset).",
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
                "auto-selected"
            } else if enabled {
                "enabled"
            } else {
                "disabled"
            };
            items.push(ConfigItem {
                label: format!("Search tool · {tool}"),
                value: format!(
                    "{} ({mode_note})",
                    if enabled { "[x]" } else { "[ ]" }
                ),
                source: source_of(snapshot, "research.search_tools"),
                description: "Press Enter to toggle whether this search tool is included in research.search_tools."
                    .to_owned(),
                reset_key: Some("research.search_tools".to_owned()),
                action: ConfigItemAction::ToggleToolInList {
                    key: "research.search_tools".to_owned(),
                    tool_name: tool.clone(),
                    enabled,
                },
                search_blob: format!("research search tool {tool}").to_ascii_lowercase(),
            });
        }
    }
    items.push(text_item(
        snapshot,
        "research.search_tools",
        "Custom search tool list (CSV)",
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
                "auto-selected"
            } else if enabled {
                "enabled"
            } else {
                "disabled"
            };
            items.push(ConfigItem {
                label: format!("Fetch tool · {tool}"),
                value: format!(
                    "{} ({mode_note})",
                    if enabled { "[x]" } else { "[ ]" }
                ),
                source: source_of(snapshot, "research.fetch_tools"),
                description: "Press Enter to toggle whether this fetch tool is included in research.fetch_tools."
                    .to_owned(),
                reset_key: Some("research.fetch_tools".to_owned()),
                action: ConfigItemAction::ToggleToolInList {
                    key: "research.fetch_tools".to_owned(),
                    tool_name: tool.clone(),
                    enabled,
                },
                search_blob: format!("research fetch tool {tool}").to_ascii_lowercase(),
            });
        }
    }
    items.push(text_item(
        snapshot,
        "research.fetch_tools",
        "Custom fetch tool list (CSV)",
        "Override comma-separated fetch tool names directly (empty = auto-discover all web_fetch tools).",
    ));
    items
}

fn build_extensions_index(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    if snapshot.extensions.is_empty() {
        return vec![info_item(
            "No extensions installed",
            String::new().as_str(),
            "Run `lh install official` or use /connect to add a custom provider extension.",
        )];
    }
    let mut items = vec![section_header("INSTALLED EXTENSIONS")];
    items.extend(snapshot.extensions.iter().map(|ext| {
        let mut tags = Vec::new();
        if ext.provider_id.is_some() {
            tags.push("provider".to_owned());
        }
        if !ext.tools.is_empty() {
            tags.push(format!("{} tool(s)", ext.tools.len()));
        }
        if !ext.config_keys.is_empty() {
            tags.push(format!("{} setting(s)", ext.config_keys.len()));
        }
        let summary = if tags.is_empty() {
            format!("v{} · {}", ext.version, ext.source_label)
        } else {
            format!(
                "v{} · {} · {}",
                ext.version,
                ext.source_label,
                tags.join(", ")
            )
        };
        let desc = ext
            .description
            .clone()
            .unwrap_or_else(|| format!("Open settings and details for {}", ext.name));
        ConfigItem {
            label: ext.name.clone(),
            value: summary,
            source: None,
            description: desc,
            reset_key: None,
            action: ConfigItemAction::OpenExtension(ext.name.clone()),
            search_blob: format!("extension {} {}", ext.name, ext.source_label)
                .to_ascii_lowercase(),
        }
    }));
    items
}

fn build_diagnostics_page(snapshot: &ConfigSnapshot) -> Vec<ConfigItem> {
    let mut items = vec![
        section_header("DEBUG LOG"),
        text_item(
            snapshot,
            "debug_log.max_bytes",
            "Debug log max bytes per file",
            "Per-session debug.jsonl rotation size threshold in bytes.",
        ),
        text_item(
            snapshot,
            "debug_log.max_files",
            "Debug log max rotated files",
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
        description: "Set any registered configuration key by exact name.".to_owned(),
        reset_key: None,
        action: ConfigItemAction::AddCustomKey,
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
                model
            }
        }
        ConfigPageId::Reasoning => {
            let effort = format_effort_badge(&value_of(snapshot, "thinking"));
            let rev = value_of(snapshot, "approval.reviewer.effort");
            if rev.is_empty() || rev == "0" {
                effort
            } else {
                format!("{effort} · reviewer {}", format_effort_badge(&rev))
            }
        }
        ConfigPageId::Editing => {
            let mode = value_of(snapshot, "edit.mode");
            let mode_label = if mode.is_empty() { "exact" } else { &mode };
            if mode_label == "lazy" {
                let apply = value_of(snapshot, "edit.apply_model");
                if apply.is_empty() {
                    "lazy".to_owned()
                } else {
                    format!("lazy · {apply}")
                }
            } else {
                mode_label.to_owned()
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
            let runner = if runner_raw.is_empty() {
                "lh"
            } else {
                runner_raw.as_str()
            };
            let ext = snapshot.external_agents.len();
            if runner == "lh" && ext == 0 {
                "lh built-in".to_owned()
            } else if ext > 0 {
                format!("{runner} · {ext} external")
            } else {
                runner.to_owned()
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

fn format_effort_badge(raw: &str) -> String {
    let numeric = raw.parse::<f64>().unwrap_or(0.0);
    let band = crate::models::effort_label(numeric);
    if raw.is_empty() {
        "0 (off)".to_owned()
    } else {
        format!("{raw} ({band})")
    }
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
        description: String::new(),
        reset_key: None,
        action: ConfigItemAction::SectionHeader,
        search_blob: String::new(),
    }
}

fn model_item(
    snapshot: &ConfigSnapshot,
    key: &str,
    label: &str,
    description: &str,
) -> ConfigItem {
    ConfigItem {
        label: label.to_owned(),
        value: display_or_unset(value_of(snapshot, key)),
        source: source_of(snapshot, key),
        description: description.to_owned(),
        reset_key: Some(key.to_owned()),
        action: ConfigItemAction::PickModel {
            key: key.to_owned(),
            label: label.to_owned(),
        },
        search_blob: format!("{key} {label} {description}").to_ascii_lowercase(),
    }
}

fn effort_item(
    snapshot: &ConfigSnapshot,
    key: &str,
    label: &str,
    description: &str,
    model_key: &'static str,
) -> ConfigItem {
    let raw = value_of(snapshot, key);
    let shown = format_effort_badge(&raw);
    ConfigItem {
        label: label.to_owned(),
        value: shown,
        source: source_of(snapshot, key),
        description: description.to_owned(),
        reset_key: Some(key.to_owned()),
        action: ConfigItemAction::EditEffort {
            key: key.to_owned(),
            label: label.to_owned(),
            model_key,
        },
        search_blob: format!("{key} {label} effort thinking {description}").to_ascii_lowercase(),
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
    ConfigItem {
        label: label.to_owned(),
        value: if current { "on" } else { "off" }.to_owned(),
        source: source_of(snapshot, key),
        description: description.to_owned(),
        reset_key: Some(key.to_owned()),
        action: ConfigItemAction::ToggleBool {
            key: key.to_owned(),
            current,
        },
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
    ConfigItem {
        label: label.to_owned(),
        value: display_or_unset(value_of(snapshot, key)),
        source: source_of(snapshot, key),
        description: description.to_owned(),
        reset_key: Some(key.to_owned()),
        action: ConfigItemAction::PickChoice {
            key: key.to_owned(),
            label: label.to_owned(),
            options,
        },
        search_blob: format!("{key} {label} {description}").to_ascii_lowercase(),
    }
}

fn text_item(
    snapshot: &ConfigSnapshot,
    key: &str,
    label: &str,
    description: &str,
) -> ConfigItem {
    ConfigItem {
        label: label.to_owned(),
        value: display_or_unset(value_of(snapshot, key)),
        source: source_of(snapshot, key),
        description: description.to_owned(),
        reset_key: Some(key.to_owned()),
        action: ConfigItemAction::EditText {
            key: key.to_owned(),
            label: label.to_owned(),
        },
        search_blob: format!("{key} {label} {description}").to_ascii_lowercase(),
    }
}

fn info_item(label: &str, value: &str, description: &str) -> ConfigItem {
    ConfigItem {
        label: label.to_owned(),
        value: value.to_owned(),
        source: None,
        description: description.to_owned(),
        reset_key: None,
        action: ConfigItemAction::InfoOnly,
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
