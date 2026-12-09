use std::sync::Arc;

use crate::{
    provider::ToolCall,
    tools::{Tool, ToolCallContext, results::ToolResult},
};

use super::{
    ask_arguments, ask_result,
    asker::{QuestionAnswer, QuestionAsker, QuestionPrompt},
};

pub struct AskTool {
    asker: Arc<dyn QuestionAsker>,
}

impl AskTool {
    pub fn new(asker: Arc<dyn QuestionAsker>) -> Self {
        Self { asker }
    }
}

fn option_schema() -> serde_json::Value {
    serde_json::json!({
        "anyOf": [
            { "type": "string" },
            {
                "type": "object",
                "properties": {
                    "label": { "type": "string" },
                    "description": { "type": "string" }
                },
                "required": ["label"],
                "additionalProperties": false
            }
        ]
    })
}

fn question_item_properties() -> serde_json::Value {
    serde_json::json!({
        "question": {
            "type": "string",
            "description": "Complete question to ask the user."
        },
        "header": {
            "type": "string",
            "description": "Short tab label (for example 'Auth' or 'Scope')."
        },
        "options": {
            "type": "array",
            "items": option_schema(),
            "description": "Available choices. Do not include an 'Other' option; custom freeform input is provided automatically unless allow_freeform is false."
        },
        "allow_freeform": {
            "type": "boolean",
            "description": "Allow a custom free-text 'Other' answer (defaults to true)."
        },
        "allow_multiple": {
            "type": "boolean",
            "description": "Set to true to allow selecting multiple options instead of a single choice (defaults to false)."
        }
    })
}

#[async_trait::async_trait]
impl Tool for AskTool {
    fn name(&self) -> &str {
        "ask"
    }

    fn description(&self) -> &str {
        "Ask the user 1 to 4 questions with single- or multi-select choices (and optional custom \
         answers and notes) when essential input or a decision cannot be inferred safely from the \
         workspace. Pass either a single question or a questions array. Put any recommended option \
         first and end its label with '(Recommended)'."
    }

    fn input_schema(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "question": {
                    "type": "string",
                    "description": "Complete question to ask the user (for a single question)."
                },
                "header": {
                    "type": "string",
                    "description": "Short tab label for the question."
                },
                "options": {
                    "type": "array",
                    "items": option_schema(),
                    "description": "Available choices. Do not include an 'Other' option; custom freeform input is provided automatically unless allow_freeform is false."
                },
                "allow_freeform": {
                    "type": "boolean",
                    "description": "Allow a custom free-text 'Other' answer (defaults to true)."
                },
                "allow_multiple": {
                    "type": "boolean",
                    "description": "Set to true to allow selecting multiple options instead of a single choice (defaults to false)."
                },
                "questions": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": 4,
                    "items": {
                        "type": "object",
                        "properties": question_item_properties(),
                        "required": ["question"],
                        "additionalProperties": false
                    },
                    "description": "Batch of 1 to 4 questions to ask together with a tab bar and review step."
                }
            },
            "additionalProperties": false
        })
    }

    async fn execute(&self, call: &ToolCall, _context: &ToolCallContext<'_>) -> ToolResult {
        let parsed = match ask_arguments::parse_arguments(&call.arguments) {
            Ok(parsed) => parsed,
            Err(error) => return ask_result::rejected(call, error.message()),
        };
        let Some(first) = parsed.questions.first().cloned() else {
            return ask_result::rejected(call, "questions must not be empty".to_owned());
        };
        let prompt = QuestionPrompt {
            call_id: call.call_id.clone(),
            question: first.question.clone(),
            options: first.options,
            allow_freeform: first.allow_freeform,
            allow_multiple: first.allow_multiple,
            questions: parsed.questions,
        };
        match self.asker.ask(&prompt).await {
            Ok(QuestionAnswer::Answered(answer)) => ask_result::answered(call, answer),
            Ok(QuestionAnswer::Declined) => ask_result::declined(call),
            Ok(QuestionAnswer::Cancelled) => ask_result::cancelled(call),
            Err(error) if error.is_unavailable() => {
                ask_result::needs_input(call, &first.question)
            }
            Err(error) => ask_result::rejected(call, error.to_string()),
        }
    }
}
