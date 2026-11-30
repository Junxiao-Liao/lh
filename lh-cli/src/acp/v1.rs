use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use agent_client_protocol::v1::{ConnectionTo, Responder, schema};
use agent_client_protocol::{Agent, Client, ConnectTo, Error, Result};
use lh_core::QuestionAnswer;
use tokio::sync::{Mutex as AsyncMutex, mpsc};

use super::{
    capabilities::{
        CONFIG_MODE_ID, CONFIG_MODEL_ID, v1_agent_capabilities, v1_agent_info, v1_auth_methods,
        v1_available_commands, v1_supports_compaction, v1_supports_form_elicitation,
        v1_supports_notices,
    },
    elicitation::OwnedQuestionRequest,
    permissions::{OwnedPermissionRequest, answer_from_option_id, v1_permission_options},
    projection::{ReplayOptions, project_entries_v1},
    runtime::{
        AcpHost, AcpSession, BridgeStreams, PromptRunOutcome, SessionBridgePipes, v1_plan_update,
    },
};

#[derive(Default)]
struct V1ConnectionState {
    notices_supported: bool,
    compaction_supported: bool,
    elicitation_supported: bool,
}

pub fn build_agent(host: Arc<AcpHost>) -> impl ConnectTo<Client> {
    let conn_state = Arc::new(AsyncMutex::new(V1ConnectionState::default()));

    Agent
        .v1()
        .name("lh")
        .on_receive_request(
            {
                let conn_state = Arc::clone(&conn_state);
                async move |request: schema::InitializeRequest,
                            responder: Responder<schema::InitializeResponse>,
                            _connection: ConnectionTo<Client>| {
                    let mut state = conn_state.lock().await;
                    state.notices_supported = v1_supports_notices(&request.client_capabilities);
                    state.compaction_supported =
                        v1_supports_compaction(&request.client_capabilities);
                    state.elicitation_supported =
                        v1_supports_form_elicitation(&request.client_capabilities);
                    let auth_methods = v1_auth_methods(&request.client_capabilities);
                    responder.respond(
                        schema::InitializeResponse::new(request.protocol_version)
                            .agent_info(v1_agent_info())
                            .agent_capabilities(v1_agent_capabilities())
                            .auth_methods(auth_methods),
                    )
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let host = Arc::clone(&host);
                let conn_state = Arc::clone(&conn_state);
                async move |request: schema::NewSessionRequest,
                            responder: Responder<schema::NewSessionResponse>,
                            connection: ConnectionTo<Client>| {
                    let (elicitation_supported, options) = {
                        let state = conn_state.lock().await;
                        (
                            state.elicitation_supported,
                            ReplayOptions {
                                notices_supported: state.notices_supported,
                                compaction_supported: state.compaction_supported,
                            },
                        )
                    };
                    let (updates_tx, updates_rx) = mpsc::unbounded_channel();
                    let created = host
                        .create_session(
                            &request.cwd,
                            elicitation_supported,
                            SessionBridgePipes::V1 {
                                updates_tx,
                                updates_rx,
                                options,
                            },
                        )
                        .await;
                    let (session, perm_rx, quest_rx, streams) = match created {
                        Ok(tuple) => tuple,
                        Err(error) => return responder.respond_with_error(error),
                    };
                    let modes = session.mode_state_v1();
                    let config_options = session.config_options_v1();
                    let available_commands = v1_available_commands(&session.skill_catalog());
                    spawn_session_bridges(
                        &connection,
                        &session,
                        perm_rx,
                        quest_rx,
                        streams,
                    );
                    let response = schema::NewSessionResponse::new(session.id.clone())
                        .modes(modes)
                        .config_options(config_options);
                    responder.respond(response)?;
                    send_update(
                        &connection,
                        &session.id,
                        schema::SessionUpdate::AvailableCommandsUpdate(
                            schema::AvailableCommandsUpdate::new(available_commands),
                        ),
                    )?;
                    Ok(())
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let host = Arc::clone(&host);
                async move |request: schema::ListSessionsRequest,
                            responder: Responder<schema::ListSessionsResponse>,
                            _connection: ConnectionTo<Client>| {
                    if request.cursor.is_some() {
                        return responder.respond_with_error(
                            Error::invalid_params().data("unsupported session/list cursor"),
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
                            let mut info =
                                schema::SessionInfo::new(item.id.as_str().to_owned(), cwd.clone());
                            if let Some(title) = item.title {
                                info = info.title(title);
                            }
                            info
                        })
                        .collect();
                    responder.respond(schema::ListSessionsResponse::new(sessions))
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let host = Arc::clone(&host);
                let conn_state = Arc::clone(&conn_state);
                async move |request: schema::LoadSessionRequest,
                            responder: Responder<schema::LoadSessionResponse>,
                            connection: ConnectionTo<Client>| {
                    let (elicitation_supported, options) = {
                        let state = conn_state.lock().await;
                        (
                            state.elicitation_supported,
                            ReplayOptions {
                                notices_supported: state.notices_supported,
                                compaction_supported: state.compaction_supported,
                            },
                        )
                    };
                    let (updates_tx, updates_rx) = mpsc::unbounded_channel();
                    let attached = host
                        .attach_existing_session(
                            request.session_id.0.as_ref(),
                            &request.cwd,
                            elicitation_supported,
                            SessionBridgePipes::V1 {
                                updates_tx,
                                updates_rx,
                                options,
                            },
                        )
                        .await;
                    let (session, perm_rx, quest_rx, streams) = match attached {
                        Ok(tuple) => tuple,
                        Err(error) => return responder.respond_with_error(error),
                    };
                    let entries = match session.active_entries().await {
                        Ok(entries) => entries,
                        Err(error) => return responder.respond_with_error(error),
                    };
                    for update in project_entries_v1(&entries) {
                        send_update(&connection, &session.id, update)?;
                    }
                    if let Ok(plan) = session.active_plan().await
                        && !plan.is_empty()
                    {
                        send_update(&connection, &session.id, v1_plan_update(&plan))?;
                    }
                    let available_commands = v1_available_commands(&session.skill_catalog());
                    send_update(
                        &connection,
                        &session.id,
                        schema::SessionUpdate::AvailableCommandsUpdate(
                            schema::AvailableCommandsUpdate::new(available_commands),
                        ),
                    )?;
                    if let Some(usage_update) = session.usage_update_v1().await {
                        send_update(&connection, &session.id, usage_update)?;
                    }
                    spawn_session_bridges(
                        &connection,
                        &session,
                        perm_rx,
                        quest_rx,
                        streams,
                    );
                    let response = schema::LoadSessionResponse::new()
                        .modes(session.mode_state_v1())
                        .config_options(session.config_options_v1());
                    responder.respond(response)
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let host = Arc::clone(&host);
                let conn_state = Arc::clone(&conn_state);
                async move |request: schema::ResumeSessionRequest,
                            responder: Responder<schema::ResumeSessionResponse>,
                            connection: ConnectionTo<Client>| {
                    let (elicitation_supported, options) = {
                        let state = conn_state.lock().await;
                        (
                            state.elicitation_supported,
                            ReplayOptions {
                                notices_supported: state.notices_supported,
                                compaction_supported: state.compaction_supported,
                            },
                        )
                    };
                    let (updates_tx, updates_rx) = mpsc::unbounded_channel();
                    let attached = host
                        .attach_existing_session(
                            request.session_id.0.as_ref(),
                            &request.cwd,
                            elicitation_supported,
                            SessionBridgePipes::V1 {
                                updates_tx,
                                updates_rx,
                                options,
                            },
                        )
                        .await;
                    let (session, perm_rx, quest_rx, streams) = match attached {
                        Ok(tuple) => tuple,
                        Err(error) => return responder.respond_with_error(error),
                    };
                    if let Ok(plan) = session.active_plan().await
                        && !plan.is_empty()
                    {
                        send_update(&connection, &session.id, v1_plan_update(&plan))?;
                    }
                    let available_commands = v1_available_commands(&session.skill_catalog());
                    send_update(
                        &connection,
                        &session.id,
                        schema::SessionUpdate::AvailableCommandsUpdate(
                            schema::AvailableCommandsUpdate::new(available_commands),
                        ),
                    )?;
                    spawn_session_bridges(
                        &connection,
                        &session,
                        perm_rx,
                        quest_rx,
                        streams,
                    );
                    let response = schema::ResumeSessionResponse::new()
                        .modes(session.mode_state_v1())
                        .config_options(session.config_options_v1());
                    responder.respond(response)
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let host = Arc::clone(&host);
                async move |request: schema::CloseSessionRequest,
                            responder: Responder<schema::CloseSessionResponse>,
                            _connection: ConnectionTo<Client>| {
                    let _ = host.close_session(request.session_id.0.as_ref()).await;
                    responder.respond(schema::CloseSessionResponse::new())
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let host = Arc::clone(&host);
                async move |request: schema::SetSessionModeRequest,
                            responder: Responder<schema::SetSessionModeResponse>,
                            connection: ConnectionTo<Client>| {
                    let session = match host.get_session(request.session_id.0.as_ref()).await {
                        Ok(session) => session,
                        Err(error) => return responder.respond_with_error(error),
                    };
                    if let Err(error) = session.set_mode_id(request.mode_id.0.as_ref()).await {
                        return responder.respond_with_error(error);
                    }
                    let mode_id = request.mode_id.clone();
                    let options = session.config_options_v1();
                    responder.respond(schema::SetSessionModeResponse::new())?;
                    let _ = send_update(
                        &connection,
                        &session.id,
                        schema::SessionUpdate::CurrentModeUpdate(schema::CurrentModeUpdate::new(
                            mode_id,
                        )),
                    );
                    let _ = send_update(
                        &connection,
                        &session.id,
                        schema::SessionUpdate::ConfigOptionUpdate(
                            schema::ConfigOptionUpdate::new(options),
                        ),
                    );
                    Ok(())
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let host = Arc::clone(&host);
                async move |request: schema::SetSessionConfigOptionRequest,
                            responder: Responder<schema::SetSessionConfigOptionResponse>,
                            connection: ConnectionTo<Client>| {
                    let session = match host.get_session(request.session_id.0.as_ref()).await {
                        Ok(session) => session,
                        Err(error) => return responder.respond_with_error(error),
                    };
                    let value = match &request.value {
                        schema::SessionConfigOptionValue::ValueId { value } => value.0.as_ref(),
                        _ => {
                            return responder.respond_with_error(
                                Error::invalid_params().data("expected select option value"),
                            );
                        }
                    };
                    match request.config_id.0.as_ref() {
                        CONFIG_MODE_ID => {
                            if let Err(error) = session.set_mode_id(value).await {
                                return responder.respond_with_error(error);
                            }
                            let _ = send_update(
                                &connection,
                                &session.id,
                                schema::SessionUpdate::CurrentModeUpdate(
                                    schema::CurrentModeUpdate::new(value.to_owned()),
                                ),
                            );
                        }
                        CONFIG_MODEL_ID => {
                            if let Err(error) = session.set_model_id(value).await {
                                return responder.respond_with_error(error);
                            }
                        }
                        other => {
                            return responder.respond_with_error(
                                Error::invalid_params()
                                    .data(format!("unknown config option `{other}`")),
                            );
                        }
                    }
                    let updated = session.config_options_v1();
                    responder.respond(schema::SetSessionConfigOptionResponse::new(updated.clone()))?;
                    let _ = send_update(
                        &connection,
                        &session.id,
                        schema::SessionUpdate::ConfigOptionUpdate(schema::ConfigOptionUpdate::new(
                            updated,
                        )),
                    );
                    Ok(())
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            {
                let host = Arc::clone(&host);
                async move |request: schema::PromptRequest,
                            responder: Responder<schema::PromptResponse>,
                            connection: ConnectionTo<Client>| {
                    let session = match host.get_session(request.session_id.0.as_ref()).await {
                        Ok(session) => session,
                        Err(error) => return responder.respond_with_error(error),
                    };
                    let prompt_text = match extract_prompt_text_v1(&request.prompt) {
                        Ok(text) => text,
                        Err(error) => return responder.respond_with_error(error),
                    };
                    let prompt_conn = connection.clone();
                    let turn_done = Arc::new(AtomicBool::new(false));
                    let _ = connection.spawn({
                        let session = Arc::clone(&session);
                        let done = Arc::clone(&turn_done);
                        async move {
                            let stop_reason = match session.run_prompt_text(&prompt_text).await {
                                Ok(PromptRunOutcome::Completed) => {
                                    if let Some(usage) = session.usage_update_v1().await {
                                        let _ = send_update(&prompt_conn, &session.id, usage);
                                    }
                                    schema::StopReason::EndTurn
                                }
                                Ok(PromptRunOutcome::Cancelled) => schema::StopReason::Cancelled,
                                Ok(PromptRunOutcome::CommandOutput { text }) => {
                                    let _ = send_update(
                                        &prompt_conn,
                                        &session.id,
                                        schema::SessionUpdate::AgentMessageChunk(
                                            schema::ContentChunk::new(
                                                schema::ContentBlock::Text(
                                                    schema::TextContent::new(text),
                                                ),
                                            ),
                                        ),
                                    );
                                    schema::StopReason::EndTurn
                                }
                                Err(error) => {
                                    done.store(true, Ordering::Relaxed);
                                    let _ = responder.respond_with_error(error);
                                    return Ok(());
                                }
                            };
                            done.store(true, Ordering::Relaxed);
                            let _ = responder.respond(schema::PromptResponse::new(stop_reason));
                            Ok(())
                        }
                    });
                    Ok(())
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_notification(
            {
                let host = Arc::clone(&host);
                async move |notification: schema::CancelNotification,
                            _connection: ConnectionTo<Client>| {
                    if let Ok(session) = host.get_session(notification.session_id.0.as_ref()).await {
                        session.request_cancel();
                    }
                    Ok(())
                }
            },
            agent_client_protocol::on_receive_notification!(),
        )
}

fn spawn_session_bridges(
    connection: &ConnectionTo<Client>,
    session: &Arc<AcpSession>,
    mut perm_rx: mpsc::UnboundedReceiver<OwnedPermissionRequest>,
    mut quest_rx: mpsc::UnboundedReceiver<OwnedQuestionRequest>,
    streams: BridgeStreams,
) {
    let update_conn = connection.clone();
    let update_sid = session.id.clone();
    let BridgeStreams::V1(mut updates_rx) = streams else {
        return;
    };
    let _ = connection.spawn(async move {
        while let Some(update) = updates_rx.recv().await {
            let _ = send_update(&update_conn, &update_sid, update);
        }
        Ok(())
    });

    let perm_conn = connection.clone();
    let perm_session = Arc::clone(session);
    let _ = connection.spawn(async move {
        let mut seq = 0u64;
        while let Some(request) = perm_rx.recv().await {
            perm_session.track_permission(&request);
            seq += 1;
            let tool_call = schema::ToolCallUpdate::new(
                format!("perm-{seq}"),
                schema::ToolCallUpdateFields::new()
                    .title(request.title.clone())
                    .raw_input(request.raw_input.clone()),
            );
            let options = v1_permission_options(&request.scopes);
            let rpc_req = schema::RequestPermissionRequest::new(
                perm_session.id.clone(),
                tool_call,
                options,
            );
            let offered_scopes = request.scopes.clone();
            let slot = Arc::clone(&request.responder);
            let _ = perm_conn
                .send_request(rpc_req)
                .on_receiving_result(move |result| async move {
                    let outcome = match result {
                        Ok(response) => match response.outcome {
                            schema::RequestPermissionOutcome::Selected(selected) => {
                                Ok(answer_from_option_id(
                                    &offered_scopes,
                                    selected.option_id.0.as_ref(),
                                ))
                            }
                            schema::RequestPermissionOutcome::Cancelled => {
                                Ok(lh_core::Answer::Reject)
                            }
                            _ => Ok(lh_core::Answer::Reject),
                        },
                        Err(error) => Err(lh_core::AnswerError::new(error.to_string())),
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
    let quest_session = Arc::clone(session);
    let _ = connection.spawn(async move {
        while let Some(request) = quest_rx.recv().await {
            quest_session.track_question(&request);
            let schema_def = build_v1_elicitation_schema(&request.prompt);
            let mode = schema::ElicitationFormMode::new(
                schema::ElicitationSessionScope::new(quest_session.id.clone())
                    .tool_call_id(schema::ToolCallId::from(request.prompt.call_id.clone())),
                schema_def,
            );
            let rpc_req =
                schema::CreateElicitationRequest::new(mode, request.prompt.question.clone());
            let slot = Arc::clone(&request.responder);
            let _ = quest_conn
                .send_request(rpc_req)
                .on_receiving_result(move |result| async move {
                    let answer = match result {
                        Ok(response) => match response.action {
                            schema::ElicitationAction::Accept(accept) => {
                                let value = accept
                                    .content
                                    .as_ref()
                                    .and_then(|map| map.get("answer"))
                                    .and_then(|val| match val {
                                        schema::ElicitationContentValue::String(s) => {
                                            Some(s.clone())
                                        }
                                        _ => None,
                                    })
                                    .unwrap_or_default();
                                Ok(QuestionAnswer::Answered(value))
                            }
                            schema::ElicitationAction::Decline => Ok(QuestionAnswer::Declined),
                            schema::ElicitationAction::Cancel => Ok(QuestionAnswer::Cancelled),
                            _ => Ok(QuestionAnswer::Cancelled),
                        },
                        Err(error) => Err(lh_core::QuestionError::new(error.to_string())),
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

fn build_v1_elicitation_schema(
    prompt: &lh_core::QuestionPrompt,
) -> schema::ElicitationSchema {
    if prompt.options.is_empty() || prompt.allow_freeform {
        return schema::ElicitationSchema::new().string("answer", true);
    }
    let enum_options: Vec<schema::EnumOption> = prompt
        .options
        .iter()
        .map(|opt| {
            let mut item = schema::EnumOption::new(opt.label.clone(), opt.label.clone());
            if let Some(desc) = &opt.description {
                item = item.description(desc.clone());
            }
            item
        })
        .collect();
    let prop = schema::StringPropertySchema::new()
        .title("Answer")
        .one_of(enum_options);
    schema::ElicitationSchema::new().property("answer", prop, true)
}

fn extract_prompt_text_v1(blocks: &[schema::ContentBlock]) -> Result<String> {
    if blocks.is_empty() {
        return Err(Error::invalid_params().data("prompt must not be empty"));
    }
    let mut parts = Vec::new();
    for block in blocks {
        match block {
            schema::ContentBlock::Text(text) => parts.push(text.text.clone()),
            schema::ContentBlock::ResourceLink(link) => parts.push(link.uri.clone()),
            _ => return Err(Error::invalid_params().data("unsupported prompt content block")),
        }
    }
    Ok(parts.join("\n"))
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
