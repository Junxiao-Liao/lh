use rust_i18n::t;
use serde_json::Value as Json;

use crate::{entry_tree::title_of_prompt, provider::ModelReference};

use super::{
    schema::CompiledSchema,
    strings::{
        BACKEND_REMOVED, CHILD_AGENT_NONEMPTY, CHILD_MODEL_REFERENCE, CHILD_PROMPT_REQUIRED,
        CHILD_SCHEMA_OBJECT, CHILD_UNKNOWN_OPTIONS,
    },
};

const OPTION_NAMES: [&str; 6] = ["agent", "label", "model", "phase", "prompt", "schema"];

pub(super) struct AgentOptions<'a> {
    pub agent: Option<&'a str>,
    pub prompt: &'a str,
    pub label: String,
    pub model: Option<ModelReference>,
    pub schema: Option<&'a Json>,
    pub phase: Option<String>,
}

impl<'a> AgentOptions<'a> {
    pub(super) fn parse(options: &'a Json) -> Result<Self, String> {
        let refused = |key: &str| t!(key).to_string();
        if given(options, "backend").is_some() {
            return Err(refused(BACKEND_REMOVED));
        }
        let agent = given(options, "agent")
            .map(|value| {
                value
                    .as_str()
                    .filter(|agent| !agent.is_empty())
                    .ok_or_else(|| refused(CHILD_AGENT_NONEMPTY))
            })
            .transpose()?;
        let prompt =
            nonempty_text(options, "prompt").ok_or_else(|| refused(CHILD_PROMPT_REQUIRED))?;
        let model = given(options, "model")
            .map(|value| {
                value
                    .as_str()
                    .and_then(ModelReference::parse)
                    .ok_or_else(|| refused(CHILD_MODEL_REFERENCE))
            })
            .transpose()?;
        Ok(Self {
            agent,
            prompt,
            label: label(options),
            model,
            schema: given(options, "schema").filter(|schema| schema.is_object()),
            phase: options["phase"].as_str().map(str::to_owned),
        })
    }
}

pub(super) fn label(options: &Json) -> String {
    nonempty_text(options, "label").map_or_else(
        || title_of_prompt(options["prompt"].as_str().unwrap_or_default()),
        str::to_owned,
    )
}

pub(super) fn schema_of_a_new_agent(options: &Json) -> Result<Option<CompiledSchema>, String> {
    let mut unknown: Vec<&str> = options
        .as_object()
        .into_iter()
        .flat_map(|options| options.keys())
        .map(String::as_str)
        .filter(|name| !OPTION_NAMES.contains(name))
        .collect();
    if !unknown.is_empty() {
        unknown.sort_unstable();
        return Err(t!(
            CHILD_UNKNOWN_OPTIONS,
            names = unknown.join(", "),
            valid = OPTION_NAMES.join(", ")
        )
        .to_string());
    }
    match given(options, "schema") {
        None => Ok(None),
        Some(schema) if schema.is_object() => CompiledSchema::compile(schema).map(Some),
        Some(_) => Err(t!(CHILD_SCHEMA_OBJECT).to_string()),
    }
}

fn given<'a>(options: &'a Json, name: &str) -> Option<&'a Json> {
    options.get(name).filter(|value| !value.is_null())
}

fn nonempty_text<'a>(options: &'a Json, name: &str) -> Option<&'a str> {
    options
        .get(name)
        .and_then(Json::as_str)
        .filter(|text| !text.is_empty())
}
