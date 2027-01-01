mod config;
mod host;
mod interactions;
mod session;
mod session_settings;
mod workspace;

use std::{
    io::{self, Write},
    sync::Arc,
};

use agent_client_protocol::{Agent, ConnectTo, Error, Stdio};
use lh_core::api::diagnostics::record_program_ready;

use super::{strings, v1 as acp_v1, v2 as acp_v2};
use crate::shutdown_signal::shutdown_requested;

pub(crate) use host::{AcpHost, OpenedSession};
pub(crate) use session::{AcpSession, PromptRunOutcome, PromptSlot, SteerOutcome};
pub(crate) use session_settings::{NATIVE_DELEGATION_META, SettingChanges};

pub async fn run() -> i32 {
    let host = Arc::new(AcpHost::new());
    let router = Agent
        .protocol_router()
        .with_v1(acp_v1::build_agent(&host))
        .with_v2(acp_v2::build_agent(&host));
    record_program_ready();
    let result = tokio::select! {
        result = router.connect_to(Stdio::new()) => result,
        () = shutdown_requested() => Ok(()),
    };
    Box::pin(host.shutdown_all()).await;
    match result {
        Ok(()) => 0,
        Err(error) => {
            let _ = writeln!(
                io::stderr().lock(),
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
    Error::new(Error::internal_error().code, detail.clone()).data(detail)
}

pub(super) fn session_not_found_error(id: &str) -> Error {
    Error::new(
        -32002,
        rust_i18n::t!(strings::ERROR_RESOURCE_NOT_FOUND).as_ref(),
    )
    .data(serde_json::json!({ "sessionId": id }))
}
