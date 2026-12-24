use std::sync::OnceLock;

use super::mode::EditMode;

static EXACT_SCHEMA: OnceLock<serde_json::Value> = OnceLock::new();
static HASHLINE_SCHEMA: OnceLock<serde_json::Value> = OnceLock::new();
static SEARCH_REPLACE_SCHEMA: OnceLock<serde_json::Value> = OnceLock::new();
static PATCH_SCHEMA: OnceLock<serde_json::Value> = OnceLock::new();
static LAZY_SCHEMA: OnceLock<serde_json::Value> = OnceLock::new();

pub(super) fn description(mode: EditMode) -> &'static str {
    crate::prompts::edit_tool_definition()
        .mode(mode.as_str())
        .description()
}

pub(super) fn input_schema(mode: EditMode) -> serde_json::Value {
    match mode {
        EditMode::Exact => EXACT_SCHEMA.get_or_init(exact_schema).clone(),
        EditMode::Hashline => HASHLINE_SCHEMA.get_or_init(hashline_schema).clone(),
        EditMode::SearchReplace => SEARCH_REPLACE_SCHEMA
            .get_or_init(search_replace_schema)
            .clone(),
        EditMode::Patch => PATCH_SCHEMA.get_or_init(patch_schema).clone(),
        EditMode::Lazy => LAZY_SCHEMA.get_or_init(lazy_schema).clone(),
    }
}

fn exact_schema() -> serde_json::Value {
    let definition = crate::prompts::edit_tool_definition().mode("exact");
    serde_json::json!({
        "type": "object",
        "properties": {
            "files": {
                "type": "array",
                "description": definition.param("files"),
                "items": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": definition.param("files.path") },
                        "edits": {
                            "type": "array",
                            "description": definition.param("files.edits"),
                            "items": {
                                "type": "object",
                                "properties": {
                                    "old_text": { "type": "string", "description": definition.param("files.edits.old_text") },
                                    "new_text": { "type": "string", "description": definition.param("files.edits.new_text") }
                                },
                                "required": ["old_text", "new_text"],
                                "additionalProperties": false
                            }
                        }
                    },
                    "required": ["path", "edits"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["files"],
        "additionalProperties": false
    })
}

fn hashline_schema() -> serde_json::Value {
    let definition = crate::prompts::edit_tool_definition().mode("hashline");
    serde_json::json!({
        "type": "object",
        "properties": { "input": { "type": "string", "description": definition.param("input") } },
        "required": ["input"],
        "additionalProperties": false
    })
}

fn search_replace_schema() -> serde_json::Value {
    let definition = crate::prompts::edit_tool_definition().mode("search_replace");
    serde_json::json!({
        "type": "object",
        "properties": {
            "files": {
                "type": "array",
                "description": definition.param("files"),
                "items": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": definition.param("files.path") },
                        "blocks": { "type": "string", "description": definition.param("files.blocks") }
                    },
                    "required": ["path", "blocks"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["files"],
        "additionalProperties": false
    })
}

fn patch_schema() -> serde_json::Value {
    let definition = crate::prompts::edit_tool_definition().mode("patch");
    serde_json::json!({
        "type": "object",
        "properties": { "diff": { "type": "string", "description": definition.param("diff") } },
        "required": ["diff"],
        "additionalProperties": false
    })
}

fn lazy_schema() -> serde_json::Value {
    let definition = crate::prompts::edit_tool_definition().mode("lazy");
    serde_json::json!({
        "type": "object",
        "properties": {
            "files": {
                "type": "array",
                "description": definition.param("files"),
                "items": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": definition.param("files.path") },
                        "skeleton": { "type": "string", "description": definition.param("files.skeleton") }
                    },
                    "required": ["path", "skeleton"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["files"],
        "additionalProperties": false
    })
}
