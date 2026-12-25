use std::{sync::Arc, time::Instant};

use crate::{
    provider::ToolCall,
    tools::{Tool, ToolCallContext, results::ToolResult},
};

use super::{
    ask_arguments, ask_result, ask_schema,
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
        ask_schema::description()
    }

    fn input_schema(&self) -> serde_json::Value {
        ask_schema::input_schema()
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let parsed = match ask_arguments::parse_arguments(&call.arguments) {
            Ok(parsed) => parsed,
            Err(error) => return ask_result::rejected(call, error.message()),
        };
        let prompt = QuestionPrompt {
            call_id: call.call_id.clone(),
            questions: parsed.questions,
        };
        let asked_at = Instant::now();
        let answer = self.asker.ask(&prompt).await;
        context
            .approval
            .add_user_wait(context.call_entry, asked_at.elapsed());
        match answer {
            Ok(QuestionAnswer::Answered(answer)) => ask_result::answered(call, answer),
            Ok(QuestionAnswer::Declined) => ask_result::declined(call),
            Ok(QuestionAnswer::Cancelled) => ask_result::cancelled(call),
            Err(error) => ask_result::rejected(call, error.to_string()),
        }
    }
}
