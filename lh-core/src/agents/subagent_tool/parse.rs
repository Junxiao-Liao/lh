use rust_i18n::t;
use serde_json::Value as Json;

use crate::{
    agents::strings::{
        ARG_AGENT_NONNULL, ARG_BACKGROUND_BOOL, ARG_CHILD_ID, ARG_CHILD_ID_REQUIRED,
        ARG_MODEL_REFERENCE, ARG_SPAWN_WITH_CHILD_ID, ARG_TASK_REQUIRED,
        ARG_TASK_REQUIRED_COMPLETED_RESUME, ARG_UNKNOWN_ACTION, ARG_UNKNOWN_KEYS,
    },
    provider::ModelReference,
    store::SessionId,
};

pub(super) enum Action {
    Spawn {
        agent: Option<String>,
        task: String,
        label: String,
        model: Option<ModelReference>,
        background: bool,
    },
    Resume {
        child_id: SessionId,
        agent: Option<String>,
        task: Option<String>,
        label: Option<String>,
        model: Option<ModelReference>,
        background: bool,
    },
    Cancel {
        child_id: SessionId,
    },
    Inspect {
        child_id: Option<SessionId>,
    },
}

const ALLOWED_KEYS: [&str; 7] = [
    "action",
    "agent",
    "background",
    "child_id",
    "description",
    "model",
    "task",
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

fn parse_optional_agent(value: &Json) -> Result<Option<String>, String> {
    match value.get("agent").filter(|value| !value.is_null()) {
        Some(value) => Ok(Some(
            value
                .as_str()
                .filter(|agent| !agent.is_empty())
                .ok_or_else(|| t!(ARG_AGENT_NONNULL).to_string())?
                .to_owned(),
        )),
        None => Ok(None),
    }
}

fn parse_optional_task(value: &Json) -> Result<Option<String>, String> {
    match value.get("task").filter(|value| !value.is_null()) {
        Some(value) => Ok(Some(
            value
                .as_str()
                .filter(|task| !task.is_empty())
                .ok_or_else(|| t!(ARG_TASK_REQUIRED).to_string())?
                .to_owned(),
        )),
        None => Ok(None),
    }
}

fn parse_optional_label(value: &Json) -> Option<String> {
    value
        .get("description")
        .and_then(Json::as_str)
        .filter(|description| !description.is_empty())
        .map(str::to_owned)
}

fn parse_optional_model(value: &Json) -> Result<Option<ModelReference>, String> {
    match value.get("model").filter(|value| !value.is_null()) {
        Some(value) => Ok(Some(
            value
                .as_str()
                .and_then(ModelReference::parse)
                .ok_or_else(|| t!(ARG_MODEL_REFERENCE).to_string())?,
        )),
        None => Ok(None),
    }
}

fn parse_background(value: &Json) -> Result<bool, String> {
    match value.get("background").filter(|value| !value.is_null()) {
        Some(value) => value
            .as_bool()
            .ok_or_else(|| t!(ARG_BACKGROUND_BOOL).to_string()),
        None => Ok(false),
    }
}

fn parse_optional_child_id(value: &Json) -> Result<Option<SessionId>, String> {
    match value.get("child_id").filter(|value| !value.is_null()) {
        Some(value) => Ok(Some(
            value
                .as_str()
                .and_then(|id| SessionId::new(id).ok())
                .ok_or_else(|| t!(ARG_CHILD_ID).to_string())?,
        )),
        None => Ok(None),
    }
}

pub(super) fn parse_action(text: &str) -> Result<Action, String> {
    let value: Json = serde_json::from_str(text).map_err(|error| error.to_string())?;
    if value.get("backend").is_some_and(|value| !value.is_null()) {
        return Err(t!(BACKEND_REMOVED).to_string());
    }
    reject_unknown_keys(&value)?;
    let child_id = parse_optional_child_id(&value)?;
    let explicit_action = value
        .get("action")
        .filter(|value| !value.is_null())
        .map(|value| {
            value
                .as_str()
                .ok_or_else(|| t!(ARG_UNKNOWN_ACTION, action = value.to_string()).to_string())
        })
        .transpose()?;
    let action_name = match explicit_action {
        Some(name) => name,
        None if child_id.is_some() => "resume",
        None => "spawn",
    };
    match action_name {
        "spawn" => {
            if explicit_action.is_some() && child_id.is_some() {
                return Err(t!(ARG_SPAWN_WITH_CHILD_ID).to_string());
            }
            let agent = parse_optional_agent(&value)?;
            let task = parse_optional_task(&value)?
                .ok_or_else(|| t!(ARG_TASK_REQUIRED).to_string())?;
            let label = parse_optional_label(&value)
                .unwrap_or_else(|| task.chars().take(100).collect());
            let model = parse_optional_model(&value)?;
            let background = parse_background(&value)?;
            Ok(Action::Spawn {
                agent,
                task,
                label,
                model,
                background,
            })
        }
        "resume" => {
            let child_id =
                child_id.ok_or_else(|| t!(ARG_CHILD_ID_REQUIRED, action = "resume").to_string())?;
            let agent = parse_optional_agent(&value)?;
            let task = parse_optional_task(&value)?;
            let label = parse_optional_label(&value);
            let model = parse_optional_model(&value)?;
            let background = parse_background(&value)?;
            Ok(Action::Resume {
                child_id,
                agent,
                task,
                label,
                model,
                background,
            })
        }
        "cancel" => {
            let child_id =
                child_id.ok_or_else(|| t!(ARG_CHILD_ID_REQUIRED, action = "cancel").to_string())?;
            Ok(Action::Cancel { child_id })
        }
        "inspect" => Ok(Action::Inspect { child_id }),
        other => Err(t!(ARG_UNKNOWN_ACTION, action = other).to_string()),
    }
}

#[async_trait::async_trait]
