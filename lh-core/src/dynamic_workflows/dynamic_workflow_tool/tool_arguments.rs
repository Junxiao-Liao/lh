use rust_i18n::t;
use serde_json::Value as Json;

use crate::{
    dynamic_workflows::strings::{
        ARG_ARGUMENTS_OBJECT, ARG_BUDGET_TOKENS, ARG_NONEMPTY_TEXT, ARG_ONE_SCRIPT,
        ARG_RESUMED_ARGUMENTS, ARG_UNKNOWN_KEYS, BACKEND_REMOVED,
    },
    session_events::DynamicWorkflowRunId,
};

const UNNAMED: &str = "model-dynamic-workflow";
const ALLOWED_KEYS: [&str; 6] = [
    "arguments",
    "budget_tokens",
    "name",
    "resume",
    "saved",
    "script",
];

fn reject_unknown_keys(value: &Json) -> Result<(), String> {
    let Some(object) = value.as_object() else {
        return Ok(());
    };
    let mut unknown: Vec<String> = object
        .keys()
        .filter(|key| !ALLOWED_KEYS.contains(&key.as_str()))
        .cloned()
        .collect();
    if unknown.is_empty() {
        return Ok(());
    }
    unknown.sort();
    Err(t!(
        ARG_UNKNOWN_KEYS,
        keys = unknown.join(", ").as_str(),
        allowed = ALLOWED_KEYS.join(", ").as_str()
    )
    .to_string())
}

pub(super) enum Request {
    ListSaved,
    Run(RunRequest),
}

pub(super) struct RunRequest {
    pub(super) script: RequestedScript,
    pub(super) arguments: Json,
    pub(super) budget_tokens: Option<u64>,
}

pub(super) enum RequestedScript {
    Written {
        name: String,
        script: String,
    },
    Saved(String),
    Resumed {
        run_id: DynamicWorkflowRunId,
        corrected_script: Option<String>,
    },
}

pub(super) fn parse_arguments(text: &str) -> Result<Request, String> {
    let value: Json = serde_json::from_str(text).map_err(|error| error.to_string())?;
    if given(&value, "backend").is_some() {
        return Err(t!(BACKEND_REMOVED).to_string());
    }
    reject_unknown_keys(&value)?;
    if value
        .as_object()
        .is_some_and(|object| object.values().all(Json::is_null))
    {
        return Ok(Request::ListSaved);
    }
    let script = match (
        nonempty_text(&value, "script")?,
        nonempty_text(&value, "saved")?,
        nonempty_text(&value, "resume")?,
    ) {
        (Some(script), None, None) => RequestedScript::Written {
            name: given(&value, "name")
                .and_then(Json::as_str)
                .filter(|name| !name.is_empty())
                .unwrap_or(UNNAMED)
                .to_owned(),
            script,
        },
        (None, Some(name), None) => RequestedScript::Saved(name),
        (corrected_script, None, Some(run_id)) => {
            if given(&value, "arguments").is_some() {
                return Err(t!(ARG_RESUMED_ARGUMENTS).to_string());
            }
            RequestedScript::Resumed {
                run_id: DynamicWorkflowRunId::new(run_id).map_err(|error| error.to_string())?,
                corrected_script,
            }
        }
        _ => return Err(t!(ARG_ONE_SCRIPT).to_string()),
    };
    let arguments = match given(&value, "arguments") {
        Some(value) if value.is_object() => value.clone(),
        Some(_) => return Err(t!(ARG_ARGUMENTS_OBJECT).to_string()),
        None => Json::Null,
    };
    let budget_tokens = given(&value, "budget_tokens")
        .map(|value| {
            value
                .as_u64()
                .filter(|budget| *budget > 0)
                .ok_or_else(|| t!(ARG_BUDGET_TOKENS).to_string())
        })
        .transpose()?;
    Ok(Request::Run(RunRequest {
        script,
        arguments,
        budget_tokens,
    }))
}

fn given<'a>(value: &'a Json, key: &str) -> Option<&'a Json> {
    value.get(key).filter(|value| !value.is_null())
}

fn nonempty_text(value: &Json, key: &str) -> Result<Option<String>, String> {
    given(value, key)
        .map(|value| {
            value
                .as_str()
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
                .ok_or_else(|| t!(ARG_NONEMPTY_TEXT, key = key).to_string())
        })
        .transpose()
}
