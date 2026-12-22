use serde_json::json;

pub(super) const MAX_QUESTIONS: usize = 4;

pub(super) fn description() -> &'static str {
    crate::prompts::ask_tool_definition().description()
}

pub(super) fn input_schema() -> serde_json::Value {
    let definition = crate::prompts::ask_tool_definition();
    json!({
        "type": "object",
        "properties": {
            "questions": {
                "type": "array",
                "minItems": 1,
                "maxItems": MAX_QUESTIONS,
                "description": definition.param("questions"),
                "items": {
                    "type": "object",
                    "properties": {
                        "question": { "type": "string", "minLength": 1, "description": definition.param("questions.question") },
                        "header": { "type": "string", "minLength": 1, "description": definition.param("questions.header") },
                        "options": {
                            "type": "array",
                            "minItems": 1,
                            "description": definition.param("questions.options"),
                            "items": {
                                "type": "object",
                                "properties": {
                                    "label": { "type": "string", "minLength": 1, "description": definition.param("questions.options.label") },
                                    "description": { "type": "string", "minLength": 1, "description": definition.param("questions.options.description") }
                                },
                                "required": ["label"],
                                "additionalProperties": false
                            }
                        },
                        "allow_freeform": { "type": "boolean", "default": true, "description": definition.param("questions.allow_freeform") },
                        "allow_multiple": { "type": "boolean", "default": false, "description": definition.param("questions.allow_multiple") }
                    },
                    "required": ["question"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["questions"],
        "additionalProperties": false
    })
}
