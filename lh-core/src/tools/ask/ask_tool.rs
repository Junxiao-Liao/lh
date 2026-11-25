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

#[async_trait::async_trait]
impl Tool for AskTool {
    fn name(&self) -> &str {
        "ask"
    }

    fn description(&self) -> &str {
        "Ask the user a question or present a selection when essential input or a decision \
         cannot be inferred safely from the workspace."
    }

    fn input_schema(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "question": { "type": "string" },
                "options": {
                    "type": "array",
                    "items": {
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
                    }
                },
                "allow_freeform": { "type": "boolean" }
            },
            "required": ["question"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, call: &ToolCall, _context: &ToolCallContext<'_>) -> ToolResult {
        let parsed = match ask_arguments::parse_arguments(&call.arguments) {
            Ok(parsed) => parsed,
            Err(error) => return ask_result::rejected(call, error.message()),
        };
        let prompt = QuestionPrompt {
            call_id: call.call_id.clone(),
            question: parsed.question.clone(),
            options: parsed.options,
            allow_freeform: parsed.allow_freeform,
        };
        match self.asker.ask(&prompt).await {
            Ok(QuestionAnswer::Answered(answer)) => ask_result::answered(call, answer),
            Ok(QuestionAnswer::Declined) => ask_result::declined(call),
            Ok(QuestionAnswer::Cancelled) => ask_result::cancelled(call),
            Err(error) if error.is_unavailable() => {
                ask_result::needs_input(call, &parsed.question)
            }
            Err(error) => ask_result::rejected(call, error.to_string()),
        }
    }
}
