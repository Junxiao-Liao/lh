mod config;
mod host;
mod interactions;
mod session;

use std::sync::Arc;

use agent_client_protocol::{Agent, ConnectTo, Error, ErrorCode, Stdio};

use super::{strings, v1 as acp_v1, v2 as acp_v2};

pub use host::{AcpHost, OpenedSession, WorkspaceContext};
pub use session::{AcpSession, PromptRunOutcome, PromptSlot, TurnQueueState};

pub async fn run() -> i32 {
    let host = Arc::new(AcpHost::new());
    let router = Agent
        .protocol_router()
        .with_v1(acp_v1::build_agent(Arc::clone(&host)))
        .with_v2(acp_v2::build_agent(Arc::clone(&host)));
    let result = router.connect_to(Stdio::new()).await;
    host.shutdown_all().await;
    match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!(
                "{}",
                rust_i18n::t!(strings::RUN_ERROR, error = error.to_string())
            );
            1
        }
    }
}

pub(super) fn error_detail(error: &Error) -> String {
    match &error.data {
        Some(serde_json::Value::String(detail)) if !detail.trim().is_empty() => detail.clone(),
        Some(data) if !data.is_null() => format!("{}: {data}", error.message),
        _ => error.message.clone(),
    }
}

pub(super) fn internal_error_with_detail(detail: String) -> Error {
    Error::new(i32::from(ErrorCode::InternalError), detail.clone()).data(detail)
}

pub(super) fn session_not_found_error(id: &str) -> Error {
    Error::new(
        -32002,
        rust_i18n::t!(strings::ERROR_RESOURCE_NOT_FOUND).as_ref(),
    )
    .data(serde_json::json!({ "sessionId": id }))
}
