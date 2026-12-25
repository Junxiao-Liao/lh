mod bridges;
mod session_handlers;
mod turn_handlers;

use std::sync::Arc;

use agent_client_protocol::{
    Agent, Client, ConnectTo, Error, Result,
    v2::{Responder, schema},
};
use tokio::sync::Mutex as AsyncMutex;

use self::{
    session_handlers::{
        handle_fork_session, handle_list_sessions, handle_new_session, handle_resume_session,
    },
    turn_handlers::{handle_prompt, handle_set_config_option, handle_steer},
};
use crate::acp::{
    capabilities::{
        AUTH_METHOD_TERMINAL_LOGIN, v2_agent_capabilities, v2_agent_info, v2_auth_methods,
        v2_supports_form_elicitation,
    },
    runtime::{AcpHost, SettingChanges},
    strings,
    system_prompt::{unsupported_mode_error, validate_sections},
};

#[derive(Default)]
struct V2ConnectionState {
    elicitation_supported: bool,
}

#[expect(
    clippy::too_many_lines,
    reason = "declarative ACP v2 route registration table"
)]
pub(super) fn build_agent(host: &Arc<AcpHost>) -> impl ConnectTo<Client> {
    let conn_state = Arc::new(AsyncMutex::new(V2ConnectionState::default()));
    let h = |host: &Arc<AcpHost>| Arc::clone(host);
    let s = |state: &Arc<AsyncMutex<V2ConnectionState>>| Arc::clone(state);
    Agent
        .v2()
        .name("lh")
        .on_receive_request(
            {
                let conn_state = s(&conn_state);
                async move |req, responder, _conn| {
                    handle_initialize(&conn_state, req, responder).await
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req, responder, _conn| handle_auth_login(req, responder).await,
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let host = h(host);
                async move |req, responder, _conn| handle_auth_logout(&host, req, responder).await
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let (host, conn_state) = (h(host), s(&conn_state));
                async move |req, responder, conn| {
                    Box::pin(handle_new_session(&host, &conn_state, req, responder, conn)).await
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let host = h(host);
                async move |req, responder, _conn| handle_list_sessions(&host, req, responder).await
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let (host, conn_state) = (h(host), s(&conn_state));
                async move |req, responder, conn| {
                    Box::pin(handle_resume_session(
                        &host,
                        &conn_state,
                        req,
                        responder,
                        conn,
                    ))
                    .await
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let (host, conn_state) = (h(host), s(&conn_state));
                async move |req, responder, conn| {
                    Box::pin(handle_fork_session(
                        &host,
                        &conn_state,
                        req,
                        responder,
                        conn,
                    ))
                    .await
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let host = h(host);
                async move |req, responder, _conn| handle_close_session(&host, req, responder).await
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let host = h(host);
                async move |req, responder, conn| {
                    handle_set_config_option(&host, req, responder, conn).await
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let host = h(host);
                async move |req, responder, conn| handle_steer(&host, req, responder, conn).await
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let host = h(host);
                async move |req, responder, conn| handle_prompt(&host, req, responder, conn).await
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_notification(
            {
                let host = h(host);
                async move |notification, _conn| handle_cancel_session(&host, notification).await
            },
            agent_client_protocol::on_receive_notification!(),
        )
}

async fn handle_close_session(
    host: &AcpHost,
    req: schema::CloseSessionRequest,
    responder: Responder<schema::CloseSessionResponse>,
) -> Result<()> {
    let _ = Box::pin(host.close_session(req.session_id.0.as_ref())).await;
    responder.respond(schema::CloseSessionResponse::new())
}

async fn handle_cancel_session(
    host: &AcpHost,
    notification: schema::CancelSessionNotification,
) -> Result<()> {
    if let Ok(session) = host.get_session(notification.session_id.0.as_ref()).await {
        session.request_cancel();
    }
    Ok(())
}

fn requested_changes(
    prompt: Option<schema::SystemPrompt>,
    meta: Option<&schema::Meta>,
) -> Result<SettingChanges> {
    Ok(SettingChanges::requested(
        parse_system_prompt(prompt)?,
        meta,
    ))
}

fn parse_system_prompt(prompt: Option<schema::SystemPrompt>) -> Result<Option<Vec<String>>> {
    let Some(prompt) = prompt else {
        return Ok(None);
    };
    if prompt.mode != schema::SystemPromptMode::Append {
        return Err(unsupported_mode_error());
    }
    validate_sections(prompt.content, |block| match block {
        schema::ContentBlock::Text(text) => Some(text.text),
        _ => None,
    })
    .map(Some)
}

async fn handle_initialize(
    conn_state: &AsyncMutex<V2ConnectionState>,
    request: schema::InitializeRequest,
    responder: Responder<schema::InitializeResponse>,
) -> Result<()> {
    let mut state = conn_state.lock().await;
    state.elicitation_supported = v2_supports_form_elicitation(&request.capabilities);
    let auth_methods = v2_auth_methods(&request.capabilities);
    responder.respond(
        schema::InitializeResponse::new(request.protocol_version, v2_agent_info())
            .capabilities(v2_agent_capabilities())
            .auth_methods(auth_methods),
    )
}

async fn handle_auth_login(
    request: schema::LoginAuthRequest,
    responder: Responder<schema::LoginAuthResponse>,
) -> Result<()> {
    if request.method_id.0.as_ref() != AUTH_METHOD_TERMINAL_LOGIN {
        return responder.respond_with_error(
            Error::invalid_params().data(
                rust_i18n::t!(
                    strings::ERROR_UNKNOWN_AUTH_METHOD,
                    method = &*request.method_id.0
                )
                .to_string(),
            ),
        );
    }
    responder.respond(schema::LoginAuthResponse::new())
}

async fn handle_auth_logout(
    host: &AcpHost,
    _request: schema::LogoutAuthRequest,
    responder: Responder<schema::LogoutAuthResponse>,
) -> Result<()> {
    match host.logout_all().await {
        Ok(()) => responder.respond(schema::LogoutAuthResponse::new()),
        Err(error) => responder.respond_with_error(error),
    }
}
