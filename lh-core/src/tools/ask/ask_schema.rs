use serde_json::json;

pub(super) const MAX_QUESTIONS: usize = 4;

pub(super) fn description() -> &'static str {
    "Ask the user for decisions or missing information you cannot infer. Always pass questions, with one decision per item. Omit options for free text, do not add Other, and place any recommended choice first marked '(Recommended)'."
}

pub(super) fn input_schema() -> serde_json::Value {
    json!({"type":"object","properties":{"questions":{"type":"array","minItems":1,"maxItems":MAX_QUESTIONS,"items":{"type":"object","properties":{"question":{"type":"string","minLength":1,"description":"One standalone question the user can answer without reading the other items."},"header":{"type":"string","minLength":1,"description":"Optional short label for the question tab."},"options":{"type":"array","minItems":1,"items":{"type":"object","properties":{"label":{"type":"string","minLength":1,"description":"Short choice label."},"description":{"type":"string","minLength":1,"description":"Brief consequence or trade-off for this choice."}},"required":["label"],"additionalProperties":false}},"allow_freeform":{"type":"boolean","default":true,"description":"Whether the user can type a custom answer instead of selecting a choice."},"allow_multiple":{"type":"boolean","default":false,"description":"Whether more than one choice can be selected. Only use this with options."}},"required":["question"],"additionalProperties":false}}},"required":["questions"],"additionalProperties":false})
}
