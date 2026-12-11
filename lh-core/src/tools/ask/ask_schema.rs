use serde_json::json;

pub(super) const MAX_QUESTIONS: usize = 4;

pub(super) fn description() -> &'static str {
    "Ask the user for a decision or missing information you cannot infer from the workspace. Always pass a questions array, even for one question. Put one decision per item and batch only independent questions. Keep questions and choices short; wait for the answers before acting. For decisions, offer distinct choices with brief trade-offs and place any recommended choice first, marked '(Recommended)'. Omit options for a free-text question. Do not add an 'Other' choice; custom answers are available by default."
}

pub(super) fn input_schema() -> serde_json::Value {
    json!({"type":"object","properties":{"questions":{"type":"array","minItems":1,"maxItems":MAX_QUESTIONS,"items":{"type":"object","properties":{"question":{"type":"string","minLength":1,"description":"One standalone question the user can answer without reading the other items."},"header":{"type":"string","minLength":1,"description":"Optional short label for the question tab."},"options":{"type":"array","minItems":1,"items":{"type":"object","properties":{"label":{"type":"string","minLength":1,"description":"Short choice label."},"description":{"type":"string","minLength":1,"description":"Brief consequence or trade-off for this choice."}},"required":["label"],"additionalProperties":false}},"allow_freeform":{"type":"boolean","default":true,"description":"Whether the user can type a custom answer instead of selecting a choice."},"allow_multiple":{"type":"boolean","default":false,"description":"Whether more than one choice can be selected. Only use this with options."}},"required":["question"],"additionalProperties":false}}},"required":["questions"],"additionalProperties":false})
}
