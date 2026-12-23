use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

pub(crate) struct ToolDefinition {
    description: Option<String>,
    params: BTreeMap<String, String>,
    modes: BTreeMap<String, ToolMode>,
}

pub(crate) struct ToolMode {
    description: String,
    params: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDefinition {
    description: Option<String>,
    params: Option<BTreeMap<String, String>>,
    modes: Option<BTreeMap<String, RawMode>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMode {
    description: String,
    params: Option<BTreeMap<String, String>>,
}

impl ToolDefinition {
    pub(crate) fn parse(source: &str) -> ToolDefinition {
        let raw: RawDefinition = toml::from_str(source)
            .unwrap_or_else(|error| panic!("embedded prompts/tools TOML failed to parse: {error}"));
        ToolDefinition {
            description: raw.description.map(|text| normalize_prose(&text)),
            params: normalize_params(raw.params),
            modes: raw
                .modes
                .unwrap_or_default()
                .into_iter()
                .map(|(name, mode)| {
                    (
                        name,
                        ToolMode {
                            description: normalize_prose(&mode.description),
                            params: normalize_params(mode.params),
                        },
                    )
                })
                .collect(),
        }
    }

    pub(crate) fn description(&self) -> &str {
        self.description.as_deref().unwrap_or_else(|| {
            panic!("embedded prompts/tools TOML is missing its tool description")
        })
    }

    pub(crate) fn param(&self, key: &str) -> &str {
        self.params.get(key).map_or_else(
            || panic!("embedded prompts/tools TOML is missing the {key} parameter description"),
            String::as_str,
        )
    }

    pub(crate) fn mode(&self, name: &str) -> &ToolMode {
        self.modes
            .get(name)
            .unwrap_or_else(|| panic!("embedded prompts/tools TOML is missing the {name} mode"))
    }
}

impl ToolMode {
    pub(crate) fn description(&self) -> &str {
        &self.description
    }

    pub(crate) fn param(&self, key: &str) -> &str {
        self.params.get(key).map_or_else(
            || panic!("embedded prompts/tools TOML is missing the {key} parameter description"),
            String::as_str,
        )
    }
}

fn normalize_params(params: Option<BTreeMap<String, String>>) -> BTreeMap<String, String> {
    params
        .unwrap_or_default()
        .into_iter()
        .map(|(key, text)| (key, normalize_prose(&text)))
        .collect()
}

fn normalize_prose(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn read_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION.get_or_init(|| ToolDefinition::parse(include_str!("../prompts/tools/read.toml")))
}

pub(crate) fn bash_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION.get_or_init(|| ToolDefinition::parse(include_str!("../prompts/tools/bash.toml")))
}

pub(crate) fn write_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION.get_or_init(|| ToolDefinition::parse(include_str!("../prompts/tools/write.toml")))
}

pub(crate) fn edit_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION.get_or_init(|| ToolDefinition::parse(include_str!("../prompts/tools/edit.toml")))
}

pub(crate) fn plan_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION.get_or_init(|| ToolDefinition::parse(include_str!("../prompts/tools/plan.toml")))
}

pub(crate) fn ask_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION.get_or_init(|| ToolDefinition::parse(include_str!("../prompts/tools/ask.toml")))
}

pub(crate) fn memory_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION.get_or_init(|| ToolDefinition::parse(include_str!("../prompts/tools/memory.toml")))
}

pub(crate) fn skill_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION.get_or_init(|| ToolDefinition::parse(include_str!("../prompts/tools/skill.toml")))
}

pub(crate) fn subagent_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION.get_or_init(|| ToolDefinition::parse(include_str!("../prompts/tools/subagent.toml")))
}

pub(crate) fn deep_research_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION
        .get_or_init(|| ToolDefinition::parse(include_str!("../prompts/tools/deep_research.toml")))
}

pub(crate) fn dynamic_workflow_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION.get_or_init(|| {
        ToolDefinition::parse(include_str!("../prompts/tools/dynamic_workflow.toml"))
    })
}

pub(crate) fn mcp_search_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION
        .get_or_init(|| ToolDefinition::parse(include_str!("../prompts/tools/mcp_search.toml")))
}

pub(crate) fn mcp_call_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION.get_or_init(|| ToolDefinition::parse(include_str!("../prompts/tools/mcp_call.toml")))
}

pub(crate) fn mcp_run_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION.get_or_init(|| ToolDefinition::parse(include_str!("../prompts/tools/mcp_run.toml")))
}

pub(crate) fn render_template(template: &str, values: &[(&str, &str)]) -> String {
    let mut rendered = String::with_capacity(template.len());
    let mut rest = template;
    while let Some((text, placeholder)) = rest.split_once("{{") {
        rendered.push_str(text);
        let (key, tail) = placeholder
            .split_once("}}")
            .unwrap_or_else(|| panic!("embedded prompt template contains an unclosed placeholder"));
        let (_, value) = values
            .iter()
            .find(|(name, _)| *name == key)
            .unwrap_or_else(|| {
                panic!("embedded prompt template placeholder {{{{{key}}}}} has no value")
            });
        rendered.push_str(value);
        rest = tail;
    }
    rendered.push_str(rest);
    rendered
}

pub(crate) fn prompt_text(file: &str) -> &str {
    file.strip_suffix('\n').unwrap_or(file)
}

pub(crate) fn section<'a>(file: &'a str, name: &str) -> &'a str {
    let header = format!("# {name}");
    let mut inside = false;
    let mut start = 0;
    let mut offset = 0;
    for line in file.split_inclusive('\n') {
        let bare = line.strip_suffix('\n').unwrap_or(line);
        if bare.starts_with("# ") {
            if inside {
                return file[start..offset].trim_matches('\n');
            }
            if bare == header {
                inside = true;
                start = offset + line.len();
            }
        }
        offset += line.len();
    }
    if inside {
        return file[start..].trim_matches('\n');
    }
    unreachable!("embedded prompt file is missing its {name} section")
}
