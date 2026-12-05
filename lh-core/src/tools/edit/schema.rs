use std::sync::OnceLock;

use super::mode::EditMode;

static EXACT_SCHEMA: OnceLock<serde_json::Value> = OnceLock::new();
static HASHLINE_SCHEMA: OnceLock<serde_json::Value> = OnceLock::new();
static SEARCH_REPLACE_SCHEMA: OnceLock<serde_json::Value> = OnceLock::new();
static PATCH_SCHEMA: OnceLock<serde_json::Value> = OnceLock::new();
static LAZY_SCHEMA: OnceLock<serde_json::Value> = OnceLock::new();

pub(super) fn description(mode: EditMode) -> &'static str {
    match mode {
        EditMode::Exact => {
            "Edit files by exact replacement: files[].edits[] with old_text and new_text. \
             old_text must match the current content exactly once, including whitespace; \
             add context to disambiguate. Read a file before editing it."
        }
        EditMode::Hashline => {
            "Edit files by hashline patch: input is *** Begin Patch / [path#TAG] sections / \
             *** End Patch with PUT N.=M: (replace), PUT <N: / PUT >N: / PUT >$: (insert), \
             CUT N.=M (delete) and + payload lines. The TAG and line numbers come from the \
             read output; only displayed lines can be anchored."
        }
        EditMode::SearchReplace => {
            "Edit files with SEARCH/REPLACE blocks: files[].blocks contains <<<<<<< SEARCH / \
             ======= / >>>>>>> REPLACE sections whose SEARCH content matches the current \
             file exactly once."
        }
        EditMode::Patch => {
            "Edit files with a unified diff: diff contains ---/+++ file headers and @@ hunks \
             with context, - and + lines. Context is sought fuzzily, so line numbers may be \
             approximate, but ambiguous context is refused."
        }
        EditMode::Lazy => {
            "Edit files by lazy skeleton: files[].skeleton is the new file with unchanged \
             regions elided as '... existing code ...' lines; a fast apply model merges it \
             into the whole file. Read the whole file first."
        }
    }
}

pub(super) fn input_schema(mode: EditMode) -> serde_json::Value {
    match mode {
        EditMode::Exact => EXACT_SCHEMA
            .get_or_init(|| {
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "files": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "path": { "type": "string" },
                                    "edits": {
                                        "type": "array",
                                        "items": {
                                            "type": "object",
                                            "properties": {
                                                "old_text": { "type": "string" },
                                                "new_text": { "type": "string" }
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
            })
            .clone(),
        EditMode::Hashline => HASHLINE_SCHEMA
            .get_or_init(|| {
                serde_json::json!({
                    "type": "object",
                    "properties": { "input": { "type": "string" } },
                    "required": ["input"],
                    "additionalProperties": false
                })
            })
            .clone(),
        EditMode::SearchReplace => SEARCH_REPLACE_SCHEMA
            .get_or_init(|| {
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "files": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "path": { "type": "string" },
                                    "blocks": { "type": "string" }
                                },
                                "required": ["path", "blocks"],
                                "additionalProperties": false
                            }
                        }
                    },
                    "required": ["files"],
                    "additionalProperties": false
                })
            })
            .clone(),
        EditMode::Patch => PATCH_SCHEMA
            .get_or_init(|| {
                serde_json::json!({
                    "type": "object",
                    "properties": { "diff": { "type": "string" } },
                    "required": ["diff"],
                    "additionalProperties": false
                })
            })
            .clone(),
        EditMode::Lazy => LAZY_SCHEMA
            .get_or_init(|| {
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "files": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "path": { "type": "string" },
                                    "skeleton": { "type": "string" }
                                },
                                "required": ["path", "skeleton"],
                                "additionalProperties": false
                            }
                        }
                    },
                    "required": ["files"],
                    "additionalProperties": false
                })
            })
            .clone(),
    }
}
