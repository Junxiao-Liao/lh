use std::sync::Arc;

use agent_client_protocol::v1::{ConnectionTo, Responder, schema};
use agent_client_protocol::{
    Agent, Client, ConnectTo, Dispatch, Error, HandleDispatchFrom, Handled, Result,
};
use lh_core::api::tools::QuestionAnswer;
use tokio::sync::{Mutex as AsyncMutex, mpsc};

use super::{
    capabilities::{
        CONFIG_MODE_ID, CONFIG_MODEL_ID, CONFIG_THOUGHT_LEVEL_ID, v1_agent_capabilities,
        v1_agent_info, v1_auth_methods, v1_available_commands, v1_supports_compaction,
        v1_supports_form_elicitation, v1_supports_notices,
    },
    config_options::{build_v1_mode_state, to_v1_config_options},
    domain::DomainUpdate,
    elicitation::OwnedQuestionRequest,
    permissions::{OwnedPermissionRequest, answer_from_option_id, v1_permission_options},
    projection::{ReplayOptions, encode_v1_update, plan_to_domain, project_entries},
    question_answers::read_v1_answers,
    question_form::{build_v1_form, form_message},
    runtime::{AcpHost, AcpSession, OpenedSession, PromptRunOutcome, PromptSlot, error_detail},
    system_prompt::{unsupported_mode_error, validate_sections},
};

#[derive(
    Debug, Clone, serde::Serialize, serde::Deserialize, agent_client_protocol::JsonRpcRequest,
)]
#[request(method = "session/set_model", response = SetSessionModelResponse)]
struct SetSessionModelRequest {
    #[serde(rename = "sessionId")]
    session_id: String,
    #[serde(rename = "modelId")]
    model_id: String,
}

#[derive(
    Debug, Clone, serde::Serialize, serde::Deserialize, agent_client_protocol::JsonRpcResponse,
)]
struct SetSessionModelResponse {}

#[derive(
    Debug, Clone, serde::Serialize, serde::Deserialize, agent_client_protocol::JsonRpcRequest,
)]
#[request(method = "session/steer", response = SteerSessionResponse)]
struct SteerSessionRequest {
    #[serde(rename = "sessionId")]
    session_id: String,
    prompt: Vec<schema::ContentBlock>,
}

#[derive(
    Debug, Clone, serde::Serialize, serde::Deserialize, agent_client_protocol::JsonRpcResponse,
)]
struct SteerSessionResponse {
    accepted: bool,
    mode: String,
}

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

pub fn build_agent(host: Arc<AcpHost>) -> impl ConnectTo<Client> {
    let conn_state = Arc::new(AsyncMutex::new(V1ConnectionState::default()));

    Agent
        .v1()
        .name("lh")
        .with_handler(V1InitializeHandler {
            conn_state: Arc::clone(&conn_state),
        })
        .on_receive_request(
            {
                let host = Arc::clone(&host);
                let conn_state = Arc::clone(&conn_state);
                async move |req, responder, conn| {
                    handle_new_session(&host, &conn_state, req, responder, conn).await
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let host = Arc::clone(&host);
                async move |req, responder, _conn| handle_list_sessions(&host, req, responder).await
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let host = Arc::clone(&host);
                let conn_state = Arc::clone(&conn_state);
                async move |req, responder, conn| {
                    handle_load_session(&host, &conn_state, req, responder, conn).await
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let host = Arc::clone(&host);
                let conn_state = Arc::clone(&conn_state);
                async move |req, responder, conn| {
                    handle_resume_session(&host, &conn_state, req, responder, conn).await
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let host = Arc::clone(&host);
                let conn_state = Arc::clone(&conn_state);
                async move |req, responder, conn| {
                    handle_fork_session(&host, &conn_state, req, responder, conn).await
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let host = Arc::clone(&host);
                async move |req: schema::CloseSessionRequest,
                            responder: Responder<schema::CloseSessionResponse>,
                            _conn: ConnectionTo<Client>| {
                    let _ = host.close_session(req.session_id.0.as_ref()).await;
                    responder.respond(schema::CloseSessionResponse::new())
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let host = Arc::clone(&host);
                async move |req, responder, conn| handle_set_mode(&host, req, responder, conn).await
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let host = Arc::clone(&host);
                async move |req, responder, conn| {
                    handle_set_config_option(&host, req, responder, conn).await
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let host = Arc::clone(&host);
                async move |req, responder, conn| {
                    handle_set_model(&host, req, responder, conn).await
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let host = Arc::clone(&host);
                async move |req, responder, conn| handle_steer(&host, req, responder, conn).await
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let host = Arc::clone(&host);
                let conn_state = Arc::clone(&conn_state);
                async move |req, responder, conn| {
                    handle_prompt(&host, &conn_state, req, responder, conn).await
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_notification(
            {
                let host = Arc::clone(&host);
                async move |notification: schema::CancelNotification,
                            _conn: ConnectionTo<Client>| {
                    if let Ok(session) = host.get_session(notification.session_id.0.as_ref()).await
                    {
                        session.request_cancel();
                    }
                    Ok(())
                }
            },
            agent_client_protocol::on_receive_notification!(),
        )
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
                                    super::strings::ERROR_INVALID_INITIALIZE,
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
                    value["agentCapabilities"]["mcpCapabilities"]["stdio"] =
                        serde_json::Value::Bool(false);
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

async fn handle_new_session(
    host: &AcpHost,
    conn_state: &AsyncMutex<V1ConnectionState>,
    request: schema::NewSessionRequest,
    responder: Responder<schema::NewSessionResponse>,
    connection: ConnectionTo<Client>,
) -> Result<()> {
    let system_sections = match parse_system_prompt(request.system_prompt) {
        Ok(sections) => sections,
        Err(error) => return responder.respond_with_error(error),
    };
    let (elicitation_supported, options) = {
        let state = conn_state.lock().await;
        (state.elicitation_supported, state.replay_options())
    };
    let OpenedSession {
        session,
        permissions,
        questions,
        updates,
    } = match host
        .create_session(&request.cwd, elicitation_supported, system_sections)
        .await
    {
        Ok(opened) => opened,
        Err(error) => return responder.respond_with_error(error),
    };
    let modes = build_v1_mode_state(session.current_mode(), cfg!(feature = "bundled"));
    session.refresh_empty_catalogs_briefly().await;
    let config_options = to_v1_config_options(&session.config_options().await);
    let available_commands = v1_available_commands(&session.skill_catalog().await);
    spawn_session_bridges(
        &connection,
        &session,
        permissions,
        questions,
        updates,
        options,
    );
    let response = schema::NewSessionResponse::new(session.id.clone())
        .modes(modes)
        .config_options(config_options);
    responder.respond(response)?;
    send_update(
        &connection,
        &session.id,
        schema::SessionUpdate::AvailableCommandsUpdate(schema::AvailableCommandsUpdate::new(
            available_commands,
        )),
    )?;
    spawn_catalog_refresh(&connection, &session);
    Ok(())
}

async fn handle_list_sessions(
    host: &AcpHost,
    request: schema::ListSessionsRequest,
    responder: Responder<schema::ListSessionsResponse>,
) -> Result<()> {
    if request.cursor.is_some() {
        return responder.respond_with_error(
            Error::invalid_params()
                .data(rust_i18n::t!(super::strings::ERROR_LIST_CURSOR).to_string()),
        );
    }
    let listings = match host.list_sessions(request.cwd.as_deref()).await {
        Ok(listings) => listings,
        Err(error) => return responder.respond_with_error(error),
    };
    let cwd = request
        .cwd
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    let sessions = listings
        .into_iter()
        .map(|item| {
            let mut info = schema::SessionInfo::new(item.id.as_str().to_owned(), cwd.clone());
            if let Some(title) = item.title {
                info = info.title(title);
            }
            info
        })
        .collect();
    responder.respond(schema::ListSessionsResponse::new(sessions))
}

async fn handle_load_session(
    host: &AcpHost,
    conn_state: &AsyncMutex<V1ConnectionState>,
    request: schema::LoadSessionRequest,
    responder: Responder<schema::LoadSessionResponse>,
    connection: ConnectionTo<Client>,
) -> Result<()> {
    let system_sections = match parse_system_prompt(request.system_prompt) {
        Ok(sections) => sections,
        Err(error) => return responder.respond_with_error(error),
    };
    let (elicitation_supported, options) = {
        let state = conn_state.lock().await;
        (state.elicitation_supported, state.replay_options())
    };
    let OpenedSession {
        session,
        permissions,
        questions,
        updates,
    } = match host
        .attach_existing_session(
            request.session_id.0.as_ref(),
            &request.cwd,
            elicitation_supported,
            system_sections,
        )
        .await
    {
        Ok(opened) => opened,
        Err(error) => return responder.respond_with_error(error),
    };
    let entries = match session.active_entries().await {
        Ok(entries) => entries,
        Err(error) => {
            let _ = host.close_session(&session.id).await;
            return responder.respond_with_error(error);
        }
    };
    for domain_update in project_entries(&entries) {
        for wire in encode_v1_update(domain_update, &options, true) {
            if let Err(error) = send_update(&connection, &session.id, wire) {
                let _ = host.close_session(&session.id).await;
                return Err(error);
            }
        }
    }
    if let Ok(plan) = session.active_plan().await
        && !plan.is_empty()
    {
        for wire in encode_v1_update(plan_to_domain(&plan), &options, true) {
            send_update(&connection, &session.id, wire)?;
        }
    }
    let available_commands = v1_available_commands(&session.skill_catalog().await);
    send_update(
        &connection,
        &session.id,
        schema::SessionUpdate::AvailableCommandsUpdate(schema::AvailableCommandsUpdate::new(
            available_commands,
        )),
    )?;
    if let Some(usage) = session.usage_snapshot().await {
        for wire in encode_v1_update(DomainUpdate::Usage(usage), &options, false) {
            send_update(&connection, &session.id, wire)?;
        }
    }
    let modes = build_v1_mode_state(session.current_mode(), cfg!(feature = "bundled"));
    let config_options = to_v1_config_options(&session.config_options().await);
    spawn_session_bridges(
        &connection,
        &session,
        permissions,
        questions,
        updates,
        options,
    );
    let response = schema::LoadSessionResponse::new()
        .modes(modes)
        .config_options(config_options);
    responder.respond(response)?;
    spawn_catalog_refresh(&connection, &session);
    Ok(())
}

async fn handle_resume_session(
    host: &AcpHost,
    conn_state: &AsyncMutex<V1ConnectionState>,
    request: schema::ResumeSessionRequest,
    responder: Responder<schema::ResumeSessionResponse>,
    connection: ConnectionTo<Client>,
) -> Result<()> {
    let system_sections = match parse_system_prompt(request.system_prompt) {
        Ok(sections) => sections,
        Err(error) => return responder.respond_with_error(error),
    };
    let (elicitation_supported, options) = {
        let state = conn_state.lock().await;
        (state.elicitation_supported, state.replay_options())
    };
    let OpenedSession {
        session,
        permissions,
        questions,
        updates,
    } = match host
        .attach_existing_session(
            request.session_id.0.as_ref(),
            &request.cwd,
            elicitation_supported,
            system_sections,
        )
        .await
    {
        Ok(opened) => opened,
        Err(error) => return responder.respond_with_error(error),
    };
    if let Ok(plan) = session.active_plan().await
        && !plan.is_empty()
    {
        for wire in encode_v1_update(plan_to_domain(&plan), &options, true) {
            send_update(&connection, &session.id, wire)?;
        }
    }
    let available_commands = v1_available_commands(&session.skill_catalog().await);
    send_update(
        &connection,
        &session.id,
        schema::SessionUpdate::AvailableCommandsUpdate(schema::AvailableCommandsUpdate::new(
            available_commands,
        )),
    )?;
    let modes = build_v1_mode_state(session.current_mode(), cfg!(feature = "bundled"));
    let config_options = to_v1_config_options(&session.config_options().await);
    spawn_session_bridges(
        &connection,
        &session,
        permissions,
        questions,
        updates,
        options,
    );
    let response = schema::ResumeSessionResponse::new()
        .modes(modes)
        .config_options(config_options);
    responder.respond(response)?;
    spawn_catalog_refresh(&connection, &session);
    Ok(())
}

async fn handle_fork_session(
    host: &AcpHost,
    conn_state: &AsyncMutex<V1ConnectionState>,
    request: schema::ForkSessionRequest,
    responder: Responder<schema::ForkSessionResponse>,
    connection: ConnectionTo<Client>,
) -> Result<()> {
    let system_sections = match parse_system_prompt(request.system_prompt) {
        Ok(sections) => sections,
        Err(error) => return responder.respond_with_error(error),
    };
    let (elicitation_supported, options) = {
        let state = conn_state.lock().await;
        (state.elicitation_supported, state.replay_options())
    };
    let OpenedSession {
        session,
        permissions,
        questions,
        updates,
    } = match host
        .fork_session(
            request.session_id.0.as_ref(),
            &request.cwd,
            elicitation_supported,
            system_sections,
        )
        .await
    {
        Ok(opened) => opened,
        Err(error) => return responder.respond_with_error(error),
    };
    let modes = build_v1_mode_state(session.current_mode(), cfg!(feature = "bundled"));
    session.refresh_empty_catalogs_briefly().await;
    let config_options = to_v1_config_options(&session.config_options().await);
    let available_commands = v1_available_commands(&session.skill_catalog().await);
    spawn_session_bridges(
        &connection,
        &session,
        permissions,
        questions,
        updates,
        options,
    );
    let response = schema::ForkSessionResponse::new(session.id.clone())
        .modes(modes)
        .config_options(config_options);
    responder.respond(response)?;
    send_update(
        &connection,
        &session.id,
        schema::SessionUpdate::AvailableCommandsUpdate(schema::AvailableCommandsUpdate::new(
            available_commands,
        )),
    )?;
    spawn_catalog_refresh(&connection, &session);
    Ok(())
}

async fn handle_set_mode(
    host: &AcpHost,
    request: schema::SetSessionModeRequest,
    responder: Responder<schema::SetSessionModeResponse>,
    connection: ConnectionTo<Client>,
) -> Result<()> {
    let session = match host.get_session(request.session_id.0.as_ref()).await {
        Ok(session) => session,
        Err(error) => return responder.respond_with_error(error),
    };
    let mode = match session.set_mode_id(request.mode_id.0.as_ref()).await {
        Ok(mode) => mode,
        Err(error) => return responder.respond_with_error(error),
    };
    let mode_id = mode.as_str().to_owned();
    let options = to_v1_config_options(&session.config_options().await);
    responder.respond(schema::SetSessionModeResponse::new())?;
    let _ = send_update(
        &connection,
        &session.id,
        schema::SessionUpdate::CurrentModeUpdate(schema::CurrentModeUpdate::new(mode_id)),
    );
    let _ = send_update(
        &connection,
        &session.id,
        schema::SessionUpdate::ConfigOptionUpdate(schema::ConfigOptionUpdate::new(options)),
    );
    Ok(())
}

async fn handle_set_config_option(
    host: &AcpHost,
    request: schema::SetSessionConfigOptionRequest,
    responder: Responder<schema::SetSessionConfigOptionResponse>,
    connection: ConnectionTo<Client>,
) -> Result<()> {
    let session = match host.get_session(request.session_id.0.as_ref()).await {
        Ok(session) => session,
        Err(error) => return responder.respond_with_error(error),
    };
    let value = match &request.value {
        schema::SessionConfigOptionValue::ValueId { value } => value.0.as_ref(),
        _ => {
            return responder
                .respond_with_error(Error::invalid_params().data(
                    rust_i18n::t!(super::strings::ERROR_SELECT_OPTION_EXPECTED).to_string(),
                ));
        }
    };
    match request.config_id.0.as_ref() {
        CONFIG_MODE_ID => {
            let mode = match session.set_mode_id(value).await {
                Ok(mode) => mode,
                Err(error) => return responder.respond_with_error(error),
            };
            let _ = send_update(
                &connection,
                &session.id,
                schema::SessionUpdate::CurrentModeUpdate(schema::CurrentModeUpdate::new(
                    mode.as_str().to_owned(),
                )),
            );
        }
        CONFIG_MODEL_ID => {
            if let Err(error) = session.set_model_id(value).await {
                return responder.respond_with_error(error);
            }
        }
        CONFIG_THOUGHT_LEVEL_ID => {
            if let Err(error) = session.set_thought_level_id(value).await {
                return responder.respond_with_error(error);
            }
        }
        other => {
            return responder.respond_with_error(
                Error::invalid_params().data(
                    rust_i18n::t!(super::strings::ERROR_UNKNOWN_CONFIG_OPTION, option = other)
                        .to_string(),
                ),
            );
        }
    }
    let updated = to_v1_config_options(&session.config_options().await);
    responder.respond(schema::SetSessionConfigOptionResponse::new(updated.clone()))?;
    send_update(
        &connection,
        &session.id,
        schema::SessionUpdate::ConfigOptionUpdate(schema::ConfigOptionUpdate::new(updated)),
    )?;
    Ok(())
}

async fn handle_set_model(
    host: &AcpHost,
    request: SetSessionModelRequest,
    responder: Responder<SetSessionModelResponse>,
    connection: ConnectionTo<Client>,
) -> Result<()> {
    let session = match host.get_session(&request.session_id).await {
        Ok(session) => session,
        Err(error) => return responder.respond_with_error(error),
    };
    if let Err(error) = session.set_model_id(&request.model_id).await {
        return responder.respond_with_error(error);
    }
    let updated = to_v1_config_options(&session.config_options().await);
    responder.respond(SetSessionModelResponse {})?;
    send_update(
        &connection,
        &session.id,
        schema::SessionUpdate::ConfigOptionUpdate(schema::ConfigOptionUpdate::new(updated)),
    )?;
    Ok(())
}

async fn handle_steer(
    host: &AcpHost,
    request: SteerSessionRequest,
    responder: Responder<SteerSessionResponse>,
    connection: ConnectionTo<Client>,
) -> Result<()> {
    let session = match host.get_session(request.session_id.as_str()).await {
        Ok(session) => session,
        Err(error) => return responder.respond_with_error(error),
    };
    let prompt_text = match extract_prompt_text_v1(&request.prompt) {
        Ok(text) => text,
        Err(error) => return responder.respond_with_error(error),
    };
    match session.steer_prompt_text(&prompt_text).await {
        Ok(true) => {
            if let Err(error) = send_update(
                &connection,
                &session.id,
                schema::SessionUpdate::UserMessageChunk(schema::ContentChunk::new(
                    schema::ContentBlock::Text(schema::TextContent::new(prompt_text)),
                )),
            ) {
                return responder.respond_with_error(error);
            }
            responder.respond(SteerSessionResponse {
                accepted: true,
                mode: "steered".to_owned(),
            })
        }
        Ok(false) => responder.respond(SteerSessionResponse {
            accepted: false,
            mode: "idle".to_owned(),
        }),
        Err(error) => responder.respond_with_error(error),
    }
}

async fn handle_prompt(
    host: &AcpHost,
    conn_state: &AsyncMutex<V1ConnectionState>,
    request: schema::PromptRequest,
    responder: Responder<schema::PromptResponse>,
    connection: ConnectionTo<Client>,
) -> Result<()> {
    let session = match host.get_session(request.session_id.0.as_ref()).await {
        Ok(session) => session,
        Err(error) => return responder.respond_with_error(error),
    };
    let prompt_text = match extract_prompt_text_v1(&request.prompt) {
        Ok(text) => text,
        Err(error) => return responder.respond_with_error(error),
    };
    let notices_supported = conn_state.lock().await.notices_supported;
    match session.admit_prompt_slot() {
        PromptSlot::Immediate => {
            spawn_prompt_v1(session, prompt_text, responder, &connection, notices_supported)
        }
        PromptSlot::Held {
            ticket,
            cancel_epoch,
        } => {
            let held_conn = connection.clone();
            let _ = connection.spawn(async move {
                match session.wait_for_turn_slot(ticket, cancel_epoch).await {
                    Ok(()) => {
                        let _ = spawn_prompt_v1(
                            session,
                            prompt_text,
                            responder,
                            &held_conn,
                            notices_supported,
                        );
                    }
                    Err(error) => {
                        let _ = responder.respond_with_error(error);
                    }
                }
                Ok(())
            });
            Ok(())
        }
    }
}

fn spawn_prompt_v1(
    session: Arc<AcpSession>,
    prompt_text: String,
    responder: Responder<schema::PromptResponse>,
    connection: &ConnectionTo<Client>,
    notices_supported: bool,
) -> Result<()> {
    let prompt_conn = connection.clone();
    let spawn_session = Arc::clone(&session);
    if let Err(error) = connection.spawn(async move {
        let stop_reason = match spawn_session.run_prompt_text(&prompt_text).await {
            Ok(PromptRunOutcome::Completed) => {
                if let Some(usage) = spawn_session.usage_snapshot().await {
                    let _ = send_update(
                        &prompt_conn,
                        &spawn_session.id,
                        schema::SessionUpdate::UsageUpdate(schema::UsageUpdate::new(
                            usage.used, usage.size,
                        )),
                    );
                }
                if spawn_session.finish_foreground_work() {
                    schema::StopReason::Cancelled
                } else {
                    schema::StopReason::EndTurn
                }
            }
            Ok(PromptRunOutcome::Cancelled) => {
                spawn_session.finish_foreground_work();
                schema::StopReason::Cancelled
            }
            Ok(PromptRunOutcome::CommandOutput { text }) => {
                let _ = send_update(
                    &prompt_conn,
                    &spawn_session.id,
                    schema::SessionUpdate::AgentMessageChunk(schema::ContentChunk::new(
                        schema::ContentBlock::Text(schema::TextContent::new(text)),
                    )),
                );
                spawn_session.finish_foreground_work();
                schema::StopReason::EndTurn
            }
            Err(error) => {
                if notices_supported {
                    let _ = send_update(
                        &prompt_conn,
                        &spawn_session.id,
                        schema::SessionUpdate::Notice(schema::Notice::new(
                            schema::NoticeSeverity::Error,
                            error_detail(&error),
                        )),
                    );
                }
                spawn_session.finish_foreground_work();
                let _ = responder.respond_with_error(error);
                return Ok(());
            }
        };
        let _ = responder.respond(schema::PromptResponse::new(stop_reason));
        Ok(())
    }) {
        session.finish_foreground_work();
        return Err(error);
    }
    Ok(())
}

fn spawn_session_bridges(
    connection: &ConnectionTo<Client>,
    session: &Arc<AcpSession>,
    mut perm_rx: mpsc::UnboundedReceiver<OwnedPermissionRequest>,
    mut quest_rx: mpsc::UnboundedReceiver<OwnedQuestionRequest>,
    mut updates_rx: mpsc::UnboundedReceiver<DomainUpdate>,
    options: ReplayOptions,
) {
    let update_conn = connection.clone();
    let update_sid = session.id.clone();
    let _ = connection.spawn(async move {
        while let Some(update) = updates_rx.recv().await {
            for wire in encode_v1_update(update, &options, false) {
                let _ = send_update(&update_conn, &update_sid, wire);
            }
        }
        Ok(())
    });

    let perm_conn = connection.clone();
    let perm_session = Arc::downgrade(session);
    let _ = connection.spawn(async move {
        let mut seq = 0u64;
        while let Some(request) = perm_rx.recv().await {
            let Some(perm_session) = perm_session.upgrade() else {
                break;
            };
            let interaction_id = perm_session.track_permission(&request);
            seq += 1;
            let mut fields = schema::ToolCallUpdateFields::new()
                .title(request.title.clone())
                .kind(super::projection::v1_tool_kind(request.kind))
                .raw_input(request.raw_input.clone());
            if !request.locations.is_empty() {
                fields = fields.locations(
                    request
                        .locations
                        .iter()
                        .map(|path| schema::ToolCallLocation::new(path.clone()))
                        .collect::<Vec<_>>(),
                );
            }
            let tool_call = schema::ToolCallUpdate::new(format!("perm-{seq}"), fields);
            let options = v1_permission_options(&request.scopes);
            let rpc_req =
                schema::RequestPermissionRequest::new(perm_session.id.clone(), tool_call, options);
            let offered_scopes = request.scopes.clone();
            let slot = Arc::clone(&request.responder);
            let release_session = Arc::downgrade(&perm_session);
            let _ = perm_conn
                .send_request(rpc_req)
                .on_receiving_result(move |result| async move {
                    if let Some(session) = release_session.upgrade() {
                        session.release_permission(interaction_id);
                    }
                    let outcome = match result {
                        Ok(response) => match response.outcome {
                            schema::RequestPermissionOutcome::Selected(selected) => {
                                Ok(answer_from_option_id(
                                    &offered_scopes,
                                    selected.option_id.0.as_ref(),
                                ))
                            }
                            schema::RequestPermissionOutcome::Cancelled => {
                                Ok(lh_core::api::tools::Answer::Reject)
                            }
                            _ => Ok(lh_core::api::tools::Answer::Reject),
                        },
                        Err(error) => Err(lh_core::api::tools::AnswerError::new(error.to_string())),
                    };
                    if let Some(tx) = slot
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .take()
                    {
                        let _ = tx.send(outcome);
                    }
                    Ok(())
                });
        }
        Ok(())
    });

    let quest_conn = connection.clone();
    let quest_session = Arc::downgrade(session);
    let _ = connection.spawn(async move {
        while let Some(request) = quest_rx.recv().await {
            let Some(quest_session) = quest_session.upgrade() else {
                break;
            };
            let interaction_id = quest_session.track_question(&request);
            let schema_def = build_v1_form(&request.prompt);
            let mode = schema::ElicitationFormMode::new(
                schema::ElicitationSessionScope::new(quest_session.id.clone())
                    .tool_call_id(schema::ToolCallId::from(request.prompt.call_id.clone())),
                schema_def,
            );
            let rpc_req =
                schema::CreateElicitationRequest::new(mode, form_message(&request.prompt));
            let prompt = request.prompt;
            let slot = Arc::clone(&request.responder);
            let release_session = Arc::downgrade(&quest_session);
            let _ =
                quest_conn
                    .send_request(rpc_req)
                    .on_receiving_result(move |result| async move {
                        if let Some(session) = release_session.upgrade() {
                            session.release_question(interaction_id);
                        }
                        let answer = match result {
                            Ok(response) => match response.action {
                                schema::ElicitationAction::Accept(accept) => {
                                    read_v1_answers(&prompt, accept.content.as_ref())
                                }
                                schema::ElicitationAction::Decline => Ok(QuestionAnswer::Declined),
                                schema::ElicitationAction::Cancel => Ok(QuestionAnswer::Cancelled),
                                _ => Ok(QuestionAnswer::Cancelled),
                            },
                            Err(error) => Err(lh_core::api::tools::QuestionError::new(error.to_string())),
                        };
                        if let Some(tx) = slot
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .take()
                        {
                            let _ = tx.send(answer);
                        }
                        Ok(())
                    });
        }
        Ok(())
    });
}

fn extract_prompt_text_v1(blocks: &[schema::ContentBlock]) -> Result<String> {
    if blocks.is_empty() {
        return Err(Error::invalid_params()
            .data(rust_i18n::t!(super::strings::ERROR_PROMPT_EMPTY).to_string()));
    }
    let mut parts = Vec::new();
    for block in blocks {
        match block {
            schema::ContentBlock::Text(text) => parts.push(text.text.clone()),
            schema::ContentBlock::ResourceLink(link) => parts.push(link.uri.clone()),
            _ => {
                return Err(Error::invalid_params()
                    .data(rust_i18n::t!(super::strings::ERROR_PROMPT_CONTENT_BLOCK).to_string()));
            }
        }
    }
    Ok(parts.join("\n"))
}

fn spawn_catalog_refresh(connection: &ConnectionTo<Client>, session: &Arc<AcpSession>) {
    let spawn_connection = connection.clone();
    let connection = connection.clone();
    let session = Arc::clone(session);
    let _ = spawn_connection.spawn(async move {
        if session.refresh_stale_catalogs().await {
            let options = to_v1_config_options(&session.config_options().await);
            let _ = send_update(
                &connection,
                &session.id,
                schema::SessionUpdate::ConfigOptionUpdate(schema::ConfigOptionUpdate::new(options)),
            );
        }
        Ok(())
    });
}

fn send_update(
    connection: &ConnectionTo<Client>,
    session_id: &str,
    update: schema::SessionUpdate,
) -> Result<()> {
    connection.send_notification(schema::SessionNotification::new(
        session_id.to_owned(),
        update,
    ))
}
