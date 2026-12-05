use std::sync::OnceLock;

use serde_json::{Map, Value, json};

static SCHEMA: OnceLock<Value> = OnceLock::new();

pub(super) fn input_schema() -> Value {
    SCHEMA.get_or_init(build_schema).clone()
}

fn build_schema() -> Value {
    let mut properties = Map::new();
    properties.insert(
        "action".to_owned(),
        json!({
            "type": "string",
            "enum": action_enum(),
            "description": "Operation to perform on lh extensions."
        }),
    );
    properties.insert(
        "name".to_owned(),
        json!({
            "type": "string",
            "description": "Extension name (required for inspect, create, copy, diff, revert; optional for sync and verify)."
        }),
    );
    properties.insert(
        "scope".to_owned(),
        json!({
            "type": "string",
            "enum": ["user", "project"],
            "description": "Extension scope: user (~/.local/share/lh/) or project (.agents/). Defaults to user for writes."
        }),
    );
    properties.insert(
        "as_name".to_owned(),
        json!({
            "type": "string",
            "description": "Optional new extension name for copy to fork under a new name instead of creating a same-name override."
        }),
    );
    properties.insert(
        "path".to_owned(),
        json!({
            "type": "string",
            "description": "Optional explicit extension directory path for verify."
        }),
    );
    properties.insert(
        "manifest".to_owned(),
        json!({
            "type": "string",
            "description": "Full TOML contents of extension.toml for create."
        }),
    );
    properties.insert(
        "entry_content".to_owned(),
        json!({
            "type": "string",
            "description": "Full Lua source contents for the manifest's entry file in create (required when the manifest sets entry; omitted for TOML-only extensions)."
        }),
    );
    properties.insert(
        "files".to_owned(),
        json!({
            "type": "object",
            "additionalProperties": { "type": "string" },
            "description": "Optional map of extra relative file paths to UTF-8 contents for create."
        }),
    );
    insert_vm_properties(&mut properties);

    json!({
        "type": "object",
        "properties": properties,
        "required": ["action"],
        "additionalProperties": false
    })
}

#[cfg(feature = "sandbox")]
fn action_enum() -> Value {
    json!([
        "list",
        "inspect",
        "create",
        "copy",
        "diff",
        "revert",
        "sync",
        "verify",
        "read_file",
        "write_file"
    ])
}

#[cfg(not(feature = "sandbox"))]
fn action_enum() -> Value {
    json!([
        "list",
        "inspect",
        "create",
        "copy",
        "diff",
        "revert",
        "sync",
        "verify"
    ])
}

#[cfg(feature = "sandbox")]
fn insert_vm_properties(properties: &mut Map<String, Value>) {
    properties.insert(
        "file".to_owned(),
        json!({
            "type": "string",
            "description": "Relative file path inside the extension directory (VM build read_file/write_file)."
        }),
    );
    properties.insert(
        "content".to_owned(),
        json!({
            "type": "string",
            "description": "Full UTF-8 file contents to write (VM build write_file)."
        }),
    );
}

#[cfg(not(feature = "sandbox"))]
fn insert_vm_properties(_properties: &mut Map<String, Value>) {}
