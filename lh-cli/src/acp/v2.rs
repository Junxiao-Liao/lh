use std::sync::Arc;

use agent_client_protocol::v2::{ConnectionTo, Responder, schema};
use agent_client_protocol::{Agent, Client, ConnectTo, Error, Result};
use lh_core::api::tools::QuestionAnswer;
use tokio::sync::{Mutex as AsyncMutex, mpsc};

use super::{
    capabilities::{
        AUTH_METHOD_TERMINAL_LOGIN, CONFIG_MODE_ID, CONFIG_MODEL_ID, CONFIG_THOUGHT_LEVEL_ID,
        v2_agent_capabilities, v2_agent_info, v2_auth_methods, v2_available_commands,
        v2_supports_form_elicitation,
    },
    config_options::to_v2_config_options,
    domain::DomainUpdate,
    elicitation::OwnedQuestionRequest,
    permissions::{OwnedPermissionRequest, answer_from_option_id, v2_permission_options},
    projection::{encode_v2_update, plan_to_domain, project_entries},
    question_answers::read_v2_answers,
    question_form::{build_v2_form, form_message},
    runtime::{AcpHost, AcpSession, OpenedSession, PromptRunOutcome, PromptSlot, error_detail},
    system_prompt::{unsupported_mode_error, validate_sections},
};

#[derive(Default)]
struct V2ConnectionState {
    elicitation_supported: bool,
}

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

pub fn build_agent(host: Arc<AcpHost>) -> impl ConnectTo<Client> {
    let conn_state = Arc::new(AsyncMutex::new(V2ConnectionState::default()));

    Agent
        .v2()
        .name("lh")
        .on_receive_request(
            {
                let conn_state = Arc::clone(&conn_state);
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
                let host = Arc::clone(&host);
                async move |req, responder, _conn| handle_auth_logout(&host, req, responder).await
            },
            agent_client_protocol::on_receive_request!(),
        )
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
                async move |req, responder, conn| {
                    handle_set_config_option(&host, req, responder, conn).await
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
                async move |req, responder, conn| handle_prompt(&host, req, responder, conn).await
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_notification(
            {
                let host = Arc::clone(&host);
                async move |notification: schema::CancelSessionNotification,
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
                    super::strings::ERROR_UNKNOWN_AUTH_METHOD,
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

async fn handle_new_session(
    host: &AcpHost,
    conn_state: &AsyncMutex<V2ConnectionState>,
    request: schema::NewSessionRequest,
    responder: Responder<schema::NewSessionResponse>,
    connection: ConnectionTo<Client>,
) -> Result<()> {
    let system_sections = match parse_system_prompt(request.system_prompt) {
        Ok(sections) => sections,
        Err(error) => return responder.respond_with_error(error),
    };
    let elicitation_supported = conn_state.lock().await.elicitation_supported;
    let OpenedSession {
        session,
        permissions,
        questions,
        updates,
    } = match host
        .create_session(request.cwd.as_ref(), elicitation_supported, system_sections)
        .await
    {
        Ok(opened) => opened,
        Err(error) => return responder.respond_with_error(error),
    };
    session.refresh_empty_catalogs_briefly().await;
    let config_options = to_v2_config_options(&session.config_options().await);
    let available_commands = v2_available_commands(&session.skill_catalog().await);
    spawn_session_bridges(&connection, &session, permissions, questions, updates);
    let response = schema::NewSessionResponse::new(session.id.clone())
        .config_options(config_options)
        .available_commands(available_commands);
    responder.respond(response)?;
    send_update(
        &connection,
        &session.id,
        schema::SessionUpdate::StateUpdate(schema::StateUpdate::Idle(
            schema::IdleStateUpdate::new(),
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
    let cwd_filter = request.cwd.as_ref().map(|p| p.as_ref());
    let listings = match host.list_sessions(cwd_filter).await {
        Ok(listings) => listings,
        Err(error) => return responder.respond_with_error(error),
    };
    let fallback_cwd = schema::AbsolutePath::new(std::env::current_dir().unwrap_or_default());
    let cwd = request.cwd.unwrap_or(fallback_cwd);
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

async fn handle_resume_session(
    host: &AcpHost,
    conn_state: &AsyncMutex<V2ConnectionState>,
    request: schema::ResumeSessionRequest,
    responder: Responder<schema::ResumeSessionResponse>,
    connection: ConnectionTo<Client>,
) -> Result<()> {
    let system_sections = match parse_system_prompt(request.system_prompt) {
        Ok(sections) => sections,
        Err(error) => return responder.respond_with_error(error),
    };
    let elicitation_supported = conn_state.lock().await.elicitation_supported;
    let replay_requested = match &request.replay_from {
        None => false,
        Some(schema::ReplayFrom::Start(_)) => true,
        Some(_) => {
            return responder.respond_with_error(
                Error::invalid_params()
                    .data(rust_i18n::t!(super::strings::ERROR_REPLAY_CURSOR).to_string()),
            );
        }
    };
    let OpenedSession {
        session,
        permissions,
        questions,
        updates,
    } = match host
        .attach_existing_session(
            request.session_id.0.as_ref(),
            request.cwd.as_ref(),
            elicitation_supported,
            system_sections,
        )
        .await
    {
        Ok(opened) => opened,
        Err(error) => return responder.respond_with_error(error),
    };
    if replay_requested {
        let entries = match session.active_entries().await {
            Ok(entries) => entries,
            Err(error) => {
                let _ = host.close_session(&session.id).await;
                return responder.respond_with_error(error);
            }
        };
        for domain_update in project_entries(&entries) {
            for wire in encode_v2_update(domain_update) {
                if let Err(error) = send_update(&connection, &session.id, wire) {
                    let _ = host.close_session(&session.id).await;
                    return Err(error);
                }
            }
        }
        if let Ok(plan) = session.active_plan().await
            && !plan.is_empty()
        {
            for wire in encode_v2_update(plan_to_domain(&plan)) {
                send_update(&connection, &session.id, wire)?;
            }
        }
        send_update(
            &connection,
            &session.id,
            schema::SessionUpdate::ReplayComplete(schema::ReplayComplete::new()),
        )?;
    }
    let config_options = to_v2_config_options(&session.config_options().await);
    let available_commands = v2_available_commands(&session.skill_catalog().await);
    spawn_session_bridges(&connection, &session, permissions, questions, updates);
    send_update(
        &connection,
        &session.id,
        schema::SessionUpdate::ConfigOptionUpdate(schema::ConfigOptionUpdate::new(
            config_options.clone(),
        )),
    )?;
    send_update(
        &connection,
        &session.id,
        schema::SessionUpdate::AvailableCommandsUpdate(schema::AvailableCommandsUpdate::new(
            available_commands.clone(),
        )),
    )?;
    if let Some(usage) = session.usage_snapshot().await {
        for wire in encode_v2_update(DomainUpdate::Usage(usage)) {
            send_update(&connection, &session.id, wire)?;
        }
    }
    send_update(
        &connection,
        &session.id,
        schema::SessionUpdate::StateUpdate(schema::StateUpdate::Idle(
            schema::IdleStateUpdate::new(),
        )),
    )?;
    responder.respond(
        schema::ResumeSessionResponse::new()
            .config_options(config_options)
            .available_commands(available_commands),
    )?;
    spawn_catalog_refresh(&connection, &session);
    Ok(())
}

async fn handle_fork_session(
    host: &AcpHost,
    conn_state: &AsyncMutex<V2ConnectionState>,
    request: schema::ForkSessionRequest,
    responder: Responder<schema::ForkSessionResponse>,
    connection: ConnectionTo<Client>,
) -> Result<()> {
    let system_sections = match parse_system_prompt(request.system_prompt) {
        Ok(sections) => sections,
        Err(error) => return responder.respond_with_error(error),
    };
    let elicitation_supported = conn_state.lock().await.elicitation_supported;
    let OpenedSession {
        session,
        permissions,
        questions,
        updates,
    } = match host
        .fork_session(
            request.session_id.0.as_ref(),
            request.cwd.as_ref(),
            elicitation_supported,
            system_sections,
        )
        .await
    {
        Ok(opened) => opened,
        Err(error) => return responder.respond_with_error(error),
    };
    session.refresh_empty_catalogs_briefly().await;
    let config_options = to_v2_config_options(&session.config_options().await);
    let available_commands = v2_available_commands(&session.skill_catalog().await);
    spawn_session_bridges(&connection, &session, permissions, questions, updates);
    let response = schema::ForkSessionResponse::new(session.id.clone())
        .config_options(config_options)
        .available_commands(available_commands);
    responder.respond(response)?;
    send_update(
        &connection,
        &session.id,
        schema::SessionUpdate::StateUpdate(schema::StateUpdate::Idle(
            schema::IdleStateUpdate::new(),
        )),
    )?;
    spawn_catalog_refresh(&connection, &session);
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
        schema::SessionConfigOptionValue::Id { value } => value.0.as_ref(),
        _ => {
            return responder
                .respond_with_error(Error::invalid_params().data(
                    rust_i18n::t!(super::strings::ERROR_SELECT_OPTION_EXPECTED).to_string(),
                ));
        }
    };
    match request.config_id.0.as_ref() {
        CONFIG_MODE_ID => {
            if let Err(error) = session.set_mode_id(value).await {
                return responder.respond_with_error(error);
            }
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
    let updated = to_v2_config_options(&session.config_options().await);
    responder.respond(schema::SetSessionConfigOptionResponse::new(updated.clone()))?;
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
    let prompt_text = match extract_prompt_text_v2(&request.prompt) {
        Ok(text) => text,
        Err(error) => return responder.respond_with_error(error),
    };
    match session.steer_prompt_text(&prompt_text).await {
        Ok(true) => {
            let message_id = session.next_message_id("user-msg");
            if let Err(error) = send_update(
                &connection,
                &session.id,
                schema::SessionUpdate::UserMessage(
                    schema::UserMessage::new(message_id).content(request.prompt),
                ),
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
    request: schema::PromptRequest,
    responder: Responder<schema::PromptResponse>,
    connection: ConnectionTo<Client>,
) -> Result<()> {
    let session = match host.get_session(request.session_id.0.as_ref()).await {
        Ok(session) => session,
        Err(error) => return responder.respond_with_error(error),
    };
    let prompt_text = match extract_prompt_text_v2(&request.prompt) {
        Ok(text) => text,
        Err(error) => return responder.respond_with_error(error),
    };
    match session.admit_prompt_slot() {
        PromptSlot::Immediate => {
            run_inserted_prompt_v2(session, prompt_text, request.prompt, responder, &connection)
        }
        PromptSlot::Held {
            ticket,
            cancel_epoch,
        } => {
            let held_conn = connection.clone();
            let _ = connection.spawn(async move {
                match session.wait_for_turn_slot(ticket, cancel_epoch).await {
                    Ok(()) => {
                        let _ = run_inserted_prompt_v2(
                            session,
                            prompt_text,
                            request.prompt,
                            responder,
                            &held_conn,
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

fn run_inserted_prompt_v2(
    session: Arc<AcpSession>,
    prompt_text: String,
    prompt_blocks: Vec<schema::ContentBlock>,
    responder: Responder<schema::PromptResponse>,
    connection: &ConnectionTo<Client>,
) -> Result<()> {
    let message_id = session.next_message_id("user-msg");
    if let Err(error) = send_update(
        connection,
        &session.id,
        schema::SessionUpdate::UserMessage(
            schema::UserMessage::new(message_id.clone()).content(prompt_blocks),
        ),
    ) {
        session.finish_foreground_work();
        return Err(error);
    }
    if let Err(error) = responder.respond(schema::PromptResponse::new(message_id)) {
        session.finish_foreground_work();
        return Err(error);
    }
    let _ = send_update(
        connection,
        &session.id,
        schema::SessionUpdate::StateUpdate(schema::StateUpdate::Running(
            schema::RunningStateUpdate::new(),
        )),
    );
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
                let assistant_id = spawn_session.next_message_id("agent-msg");
                let _ = send_update(
                    &prompt_conn,
                    &spawn_session.id,
                    schema::SessionUpdate::AgentMessage(
                        schema::AgentMessage::new(assistant_id).content(vec![
                            schema::ContentBlock::Text(schema::TextContent::new(text)),
                        ]),
                    ),
                );
                spawn_session.finish_foreground_work();
                schema::StopReason::EndTurn
            }
            Err(error) => {
                let _ = send_update(
                    &prompt_conn,
                    &spawn_session.id,
                    schema::SessionUpdate::Notice(schema::Notice::new(
                        schema::NoticeSeverity::Error,
                        error_detail(&error),
                    )),
                );
                spawn_session.finish_foreground_work();
                schema::StopReason::Error(
                    schema::ErrorStopReason::new().error(schema::Error::from(error)),
                )
            }
        };
        let _ = send_update(
            &prompt_conn,
            &spawn_session.id,
            schema::SessionUpdate::StateUpdate(schema::StateUpdate::Idle(
                schema::IdleStateUpdate::new().stop_reason(stop_reason),
            )),
        );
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
) {
    let update_conn = connection.clone();
    let update_sid = session.id.clone();
    let _ = connection.spawn(async move {
        while let Some(update) = updates_rx.recv().await {
            for wire in encode_v2_update(update) {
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
            let _ = send_update(
                &perm_conn,
                &perm_session.id,
                schema::SessionUpdate::StateUpdate(schema::StateUpdate::RequiresAction(
                    schema::RequiresActionStateUpdate::new(),
                )),
            );
            let subject = match request.command {
                Some(command) => schema::RequestPermissionSubject::Command(
                    schema::CommandPermissionSubject::new(
                        command,
                        schema::AbsolutePath::new(perm_session.cwd.clone()),
                    ),
                ),
                None => {
                    let mut update = schema::ToolCallUpdate::new(format!("perm-{seq}"))
                        .title(request.title.clone())
                        .kind(super::projection::v2_tool_kind(request.kind))
                        .raw_input(request.raw_input.clone());
                    if !request.locations.is_empty() {
                        update = update.locations(
                            request
                                .locations
                                .iter()
                                .map(|path| {
                                    schema::ToolCallLocation::new(schema::AbsolutePath::new(
                                        path.clone(),
                                    ))
                                })
                                .collect::<Vec<_>>(),
                        );
                    }
                    schema::RequestPermissionSubject::ToolCall(Box::new(
                        schema::ToolCallPermissionSubject::new(update),
                    ))
                }
            };
            let options = v2_permission_options(&request.scopes);
            let rpc_req = schema::RequestPermissionRequest::new(
                perm_session.id.clone(),
                request.title.clone(),
                options,
            )
            .description(request.description.clone())
            .subject(subject);
            let offered_scopes = request.scopes.clone();
            let slot = Arc::clone(&request.responder);
            let resume_conn = perm_conn.clone();
            let resume_sid = perm_session.id.clone();
            let release_session = Arc::downgrade(&perm_session);
            let _ = perm_conn
                .send_request(rpc_req)
                .on_receiving_result(move |result| async move {
                    if let Some(session) = release_session.upgrade() {
                        session.release_permission(interaction_id);
                    }
                    let _ = send_update(
                        &resume_conn,
                        &resume_sid,
                        schema::SessionUpdate::StateUpdate(schema::StateUpdate::Running(
                            schema::RunningStateUpdate::new(),
                        )),
                    );
                    let outcome = match result {
                        Ok(response) => match response.outcome {
                            schema::RequestPermissionOutcome::Selected(selected) => {
                                Ok(answer_from_option_id(
                                    &offered_scopes,
                                    selected.option_id.0.as_ref(),
                                ))
                            }
                            schema::RequestPermissionOutcome::Cancelled(_) => {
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
            let _ = send_update(
                &quest_conn,
                &quest_session.id,
                schema::SessionUpdate::StateUpdate(schema::StateUpdate::RequiresAction(
                    schema::RequiresActionStateUpdate::new(),
                )),
            );
            let schema_def = build_v2_form(&request.prompt);
            let mode = schema::ElicitationFormMode::new(
                schema::ElicitationSessionScope::new(quest_session.id.clone())
                    .tool_call_id(schema::ToolCallId::from(request.prompt.call_id.clone())),
                schema_def,
            );
            let rpc_req =
                schema::CreateElicitationRequest::new(mode, form_message(&request.prompt));
            let prompt = request.prompt;
            let slot = Arc::clone(&request.responder);
            let resume_conn = quest_conn.clone();
            let resume_sid = quest_session.id.clone();
            let release_session = Arc::downgrade(&quest_session);
            let _ =
                quest_conn
                    .send_request(rpc_req)
                    .on_receiving_result(move |result| async move {
                        if let Some(session) = release_session.upgrade() {
                            session.release_question(interaction_id);
                        }
                        let _ = send_update(
                            &resume_conn,
                            &resume_sid,
                            schema::SessionUpdate::StateUpdate(schema::StateUpdate::Running(
                                schema::RunningStateUpdate::new(),
                            )),
                        );
                        let answer = match result {
                            Ok(response) => match response.action {
                                schema::ElicitationAction::Accept(accept) => {
                                    read_v2_answers(&prompt, accept.content.as_ref())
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

fn extract_prompt_text_v2(blocks: &[schema::ContentBlock]) -> Result<String> {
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
            let options = to_v2_config_options(&session.config_options().await);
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
    connection.send_notification(schema::UpdateSessionNotification::new(
        session_id.to_owned(),
        update,
    ))
}
