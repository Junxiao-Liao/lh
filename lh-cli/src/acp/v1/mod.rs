mod bridges;
mod session_handlers;
mod turn_handlers;

use std::sync::Arc;

use agent_client_protocol::{
    Agent, Client, ConnectTo, Dispatch, Error, HandleDispatchFrom, Handled, Result,
    v1::{Responder, schema},
};
use tokio::sync::Mutex as AsyncMutex;

use self::{
    session_handlers::{
        handle_fork_session, handle_list_sessions, handle_load_session, handle_new_session,
        handle_resume_session,
    },
    turn_handlers::{
        handle_prompt, handle_set_config_option, handle_set_mode, handle_set_model, handle_steer,
    },
};
use crate::acp::{
    capabilities::{
        v1_agent_capabilities, v1_agent_info, v1_auth_methods, v1_supports_compaction,
        v1_supports_form_elicitation, v1_supports_notices,
    },
    projection::ReplayOptions,
    runtime::{AcpHost, SettingChanges},
    strings,
    system_prompt::{unsupported_mode_error, validate_sections},
};

#[derive(Default)]
struct V1ConnectionState {
    notices_supported: bool,
    compaction_supported: bool,
    elicitation_supported: bool,
}

impl V1ConnectionState {
    fn replay_options(&self) -> ReplayOptions {
        ReplayOptions {
            notices_supported: self.notices_supported,
            compaction_supported: self.compaction_supported,
        }
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "declarative ACP v1 route registration table"
)]
pub(super) fn build_agent(host: &Arc<AcpHost>) -> impl ConnectTo<Client> {
    let conn_state = Arc::new(AsyncMutex::new(V1ConnectionState::default()));
    let h = |host: &Arc<AcpHost>| Arc::clone(host);
    let s = |state: &Arc<AsyncMutex<V1ConnectionState>>| Arc::clone(state);
    Agent
        .v1()
        .name("lh")
        .with_handler(V1InitializeHandler {
            conn_state: s(&conn_state),
        })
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
                    Box::pin(handle_load_session(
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
                async move |req, responder, conn| handle_set_mode(&host, req, responder, conn).await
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
                async move |req, responder, conn| {
                    handle_set_model(&host, req, responder, conn).await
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
                let (host, conn_state) = (h(host), s(&conn_state));
                async move |req, responder, conn| {
                    handle_prompt(&host, &conn_state, req, responder, conn).await
                }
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
    notification: schema::CancelNotification,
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

struct V1InitializeHandler {
    conn_state: Arc<AsyncMutex<V1ConnectionState>>,
}

impl HandleDispatchFrom<Client> for V1InitializeHandler {
    fn handle_dispatch_from(
        &mut self,
        message: Dispatch,
        _connection: agent_client_protocol::ConnectionTo<Client>,
    ) -> impl std::future::Future<Output = Result<Handled<Dispatch>>> + Send {
        let conn_state = Arc::clone(&self.conn_state);
        async move {
            match message {
                Dispatch::Request(request, responder) if request.method() == "initialize" => {
                    let request: schema::InitializeRequest =
                        serde_json::from_value(request.params.clone()).map_err(|error| {
                            Error::invalid_params().data(
                                rust_i18n::t!(
                                    strings::ERROR_INVALID_INITIALIZE,
                                    error = error.to_string()
                                )
                                .to_string(),
                            )
                        })?;
                    let mut state = conn_state.lock().await;
                    state.notices_supported = v1_supports_notices(&request.client_capabilities);
                    state.compaction_supported =
                        v1_supports_compaction(&request.client_capabilities);
                    state.elicitation_supported =
                        v1_supports_form_elicitation(&request.client_capabilities);
                    let auth_methods = v1_auth_methods(&request.client_capabilities);
                    drop(state);
                    let response = schema::InitializeResponse::new(request.protocol_version)
                        .agent_info(v1_agent_info())
                        .agent_capabilities(v1_agent_capabilities())
                        .auth_methods(auth_methods);
                    let mut value = serde_json::to_value(response)
                        .map_err(|error| Error::internal_error().data(error.to_string()))?;
                    if let Some(mcp) = value
                        .get_mut("agentCapabilities")
                        .and_then(|caps| caps.get_mut("mcpCapabilities"))
                        .and_then(serde_json::Value::as_object_mut)
                    {
                        mcp.insert("stdio".to_owned(), serde_json::Value::Bool(false));
                    }
                    responder.respond(value)?;
                    Ok(Handled::Yes)
                }
                message => Ok(Handled::No {
                    message,
                    retry: false,
                }),
            }
        }
    }

    fn describe_chain(&self) -> impl std::fmt::Debug {
        "v1 initialize"
    }
}
