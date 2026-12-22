use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

pub struct ToolDefinition {
    description: Option<String>,
    params: BTreeMap<String, String>,
    modes: BTreeMap<String, ToolMode>,
}

pub struct ToolMode {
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
    pub fn parse(source: &str) -> ToolDefinition {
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

    pub fn description(&self) -> &str {
        self.description.as_deref().unwrap_or_else(|| {
            panic!("embedded prompts/tools TOML is missing its tool description")
        })
    }

    pub fn param(&self, key: &str) -> &str {
        self.params.get(key).map(String::as_str).unwrap_or_else(|| {
            panic!("embedded prompts/tools TOML is missing the {key} parameter description")
        })
    }

    pub fn mode(&self, name: &str) -> &ToolMode {
        self.modes
            .get(name)
            .unwrap_or_else(|| panic!("embedded prompts/tools TOML is missing the {name} mode"))
    }
}

impl ToolMode {
    pub fn description(&self) -> &str {
        &self.description
    }

    pub fn param(&self, key: &str) -> &str {
        self.params.get(key).map(String::as_str).unwrap_or_else(|| {
            panic!("embedded prompts/tools TOML is missing the {key} parameter description")
        })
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

pub fn read_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION.get_or_init(|| ToolDefinition::parse(include_str!("../prompts/tools/read.toml")))
}

pub fn bash_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION.get_or_init(|| ToolDefinition::parse(include_str!("../prompts/tools/bash.toml")))
}

pub fn write_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION.get_or_init(|| ToolDefinition::parse(include_str!("../prompts/tools/write.toml")))
}

pub fn edit_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION.get_or_init(|| ToolDefinition::parse(include_str!("../prompts/tools/edit.toml")))
}

pub fn plan_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION.get_or_init(|| ToolDefinition::parse(include_str!("../prompts/tools/plan.toml")))
}

pub fn ask_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION.get_or_init(|| ToolDefinition::parse(include_str!("../prompts/tools/ask.toml")))
}

pub fn memory_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION.get_or_init(|| ToolDefinition::parse(include_str!("../prompts/tools/memory.toml")))
}

pub fn skill_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION.get_or_init(|| ToolDefinition::parse(include_str!("../prompts/tools/skill.toml")))
}

pub fn subagent_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION.get_or_init(|| ToolDefinition::parse(include_str!("../prompts/tools/subagent.toml")))
}

pub fn deep_research_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION
        .get_or_init(|| ToolDefinition::parse(include_str!("../prompts/tools/deep_research.toml")))
}

pub fn dynamic_workflow_tool_definition() -> &'static ToolDefinition {
    static DEFINITION: OnceLock<ToolDefinition> = OnceLock::new();
    DEFINITION.get_or_init(|| {
        ToolDefinition::parse(include_str!("../prompts/tools/dynamic_workflow.toml"))
    })
}

pub fn render_template(template: &str, values: &[(&str, &str)]) -> String {
    if let Some(key) = unresolved_placeholder(template, values) {
        panic!("embedded prompt template placeholder {{{{{key}}}}} has no value");
    }
    let mut rendered = template.to_owned();
    for (key, value) in values {
        rendered = rendered.replace(&format!("{{{{{key}}}}}"), value);
    }
    rendered
}

fn unresolved_placeholder(template: &str, values: &[(&str, &str)]) -> Option<String> {
    let bytes = template.as_bytes();
    let mut index = 0;
    while index + 1 < bytes.len() {
        if bytes[index] == b'{'
            && bytes[index + 1] == b'{'
            && let Some(close) = template[index + 2..].find("}}")
        {
            let key = &template[index + 2..index + 2 + close];
            if !key.is_empty()
                && key
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
                && !values.iter().any(|(name, _)| *name == key)
            {
                return Some(key.to_owned());
            }
            index += 2 + close + 2;
            continue;
        }
        index += 1;
    }
    None
}

pub fn prompt_text(file: &str) -> &str {
    file.strip_suffix('\n').unwrap_or(file)
}

pub fn section<'a>(file: &'a str, name: &str) -> &'a str {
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
