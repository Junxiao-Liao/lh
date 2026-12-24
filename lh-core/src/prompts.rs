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
        let Ok(raw) = toml::from_str::<RawDefinition>(source) else {
            return ToolDefinition {
                description: None,
                params: BTreeMap::new(),
                modes: BTreeMap::new(),
            };
        };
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
        self.description.as_deref().unwrap_or("")
    }

    pub(crate) fn param(&self, key: &str) -> &str {
        self.params.get(key).map_or("", String::as_str)
    }

    pub(crate) fn mode(&self, name: &str) -> &ToolMode {
        static EMPTY_MODE: OnceLock<ToolMode> = OnceLock::new();
        self.modes.get(name).unwrap_or_else(|| {
            EMPTY_MODE.get_or_init(|| ToolMode {
                description: String::new(),
                params: BTreeMap::new(),
            })
        })
    }
}

impl ToolMode {
    pub(crate) fn description(&self) -> &str {
        &self.description
    }

    pub(crate) fn param(&self, key: &str) -> &str {
        self.params.get(key).map_or("", String::as_str)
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
        let Some((key, tail)) = placeholder.split_once("}}") else {
            rendered.push_str("{{");
            rendered.push_str(placeholder);
            return rendered;
        };
        if let Some((_, value)) = values.iter().find(|(name, _)| *name == key) {
            rendered.push_str(value);
        }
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
                return file.get(start..offset).unwrap_or("").trim_matches('\n');
            }
            if bare == header {
                inside = true;
                start = offset + line.len();
            }
        }
        offset += line.len();
    }
    if inside {
        return file.get(start..).unwrap_or("").trim_matches('\n');
    }
    ""
}
