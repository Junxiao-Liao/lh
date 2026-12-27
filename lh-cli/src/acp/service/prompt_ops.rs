use std::sync::Arc;

use agent_client_protocol::{Error, Result};

use crate::acp::{
    domain::UsageSnapshot,
    runtime::{AcpHost, AcpSession, PromptRunOutcome, SteerOutcome, error_detail},
    strings,
};

pub(crate) enum TurnExecutionResult {
    Completed {
        usage: Option<UsageSnapshot>,
        cancelled: bool,
    },
    Cancelled,
    CommandOutput {
        text: String,
    },
    Failed {
        error: Error,
        detail: String,
    },
}

pub(crate) fn extract_prompt_text<B>(
    blocks: &[B],
    extract: impl Fn(&B) -> Option<String>,
) -> Result<String> {
    if blocks.is_empty() {
        return Err(
            Error::invalid_params().data(rust_i18n::t!(strings::ERROR_PROMPT_EMPTY).to_string())
        );
    }
    let mut parts = Vec::with_capacity(blocks.len());
    for block in blocks {
        let Some(part) = extract(block) else {
            return Err(Error::invalid_params()
                .data(rust_i18n::t!(strings::ERROR_PROMPT_CONTENT_BLOCK).to_string()));
        };
        parts.push(part);
    }
    Ok(parts.join("\n"))
}

pub(crate) async fn execute_prompt_turn(
    session: &Arc<AcpSession>,
    prompt_text: &str,
) -> TurnExecutionResult {
    match Box::pin(session.run_prompt_text(prompt_text)).await {
        Ok(PromptRunOutcome::Completed) => {
            let usage = session.usage_snapshot().await;
            let cancelled = session.finish_foreground_work();
            TurnExecutionResult::Completed { usage, cancelled }
        }
        Ok(PromptRunOutcome::Cancelled) => {
            session.finish_foreground_work();
            TurnExecutionResult::Cancelled
        }
        Ok(PromptRunOutcome::CommandOutput { text }) => {
            session.finish_foreground_work();
            TurnExecutionResult::CommandOutput { text }
        }
        Err(error) => {
            let detail = error_detail(&error);
            session.finish_foreground_work();
            TurnExecutionResult::Failed { error, detail }
        }
    }
}

pub(crate) async fn steer_session_prompt(
    host: &AcpHost,
    session_id: &str,
    prompt_text: &str,
) -> Result<(Arc<AcpSession>, SteerOutcome)> {
    let session = host.get_session(session_id).await?;
    let outcome = session.steer_prompt_text(prompt_text).await?;
    Ok((session, outcome))
}
