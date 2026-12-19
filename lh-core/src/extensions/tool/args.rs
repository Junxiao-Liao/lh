use std::path::{Component, Path};

use serde_json::{Map, Value};

use crate::extensions::install::InstallScope;

pub(super) fn parse_action_args(raw: &str) -> Result<(String, Map<String, Value>), String> {
    let parsed: Value =
        serde_json::from_str(raw).map_err(|error| format!("invalid JSON arguments: {error}"))?;
    let Value::Object(args) = parsed else {
        return Err("arguments must be a JSON object".to_owned());
    };
    let Some(action) = args
        .get("action")
        .and_then(Value::as_str)
        .map(str::to_owned)
    else {
        return Err("missing required string field action".to_owned());
    };
    Ok((action, args))
}

pub(super) fn optional_non_empty(args: &Map<String, Value>, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

pub(super) fn parse_optional_scope(
    args: &Map<String, Value>,
) -> Result<Option<InstallScope>, String> {
    match args.get("scope") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => match text.trim().to_ascii_lowercase().as_str() {
            "user" => Ok(Some(InstallScope::User)),
            "project" | "local" => Ok(Some(InstallScope::Project)),
            other => Err(format!("invalid scope {other}: expected user or project")),
        },
        Some(_) => Err("scope must be a string (user or project)".to_owned()),
    }
}

pub(super) fn validate_relative_path(relative: &str) -> Result<(), String> {
    let trimmed = relative.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err("file path must not be empty".to_owned());
    }
    let path = Path::new(trimmed);
    if path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(format!(
            "file path {trimmed} escapes the extension directory"
        ));
    }
    Ok(())
}

pub(super) fn parse_extra_files(
    args: &Map<String, Value>,
) -> Result<Vec<(String, String)>, String> {
    let mut extra_files = Vec::new();
    if let Some(files_val) = args.get("files") {
        let Some(map) = files_val.as_object() else {
            return Err("files must be an object mapping path to text".to_owned());
        };
        for (rel, val) in map {
            let Some(text) = val.as_str() else {
                return Err(format!("files[{rel}] must be a string"));
            };
            validate_relative_path(rel)?;
            extra_files.push((rel.clone(), text.to_owned()));
        }
    }
    Ok(extra_files)
}
