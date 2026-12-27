use std::sync::Arc;

use agent_client_protocol::v1::{ConnectionTo, Responder, schema};
use agent_client_protocol::{Client, Result};
use lh_core::api::tools::{Answer, AnswerError, QuestionAnswer, QuestionError};
use tokio::sync::mpsc;

use crate::acp::{
    config_options::to_v1_config_options,
    domain::DomainUpdate,
    elicitation::OwnedQuestionRequest,
    permissions::{OwnedPermissionRequest, answer_from_option_id, v1_permission_options},
    projection::{ReplayOptions, encode_v1_update, v1_tool_kind},
    question_answers::read_v1_answers,
    question_form::{build_v1_form, form_message},
    runtime::AcpSession,
    service::{
        bridges::settle_responder,
        prompt_ops::{TurnExecutionResult, execute_prompt_turn},
    },
};

pub(super) fn spawn_prompt_v1(
    session: &Arc<AcpSession>,
    prompt_text: String,
    responder: Responder<schema::PromptResponse>,
    connection: &ConnectionTo<Client>,
    notices_supported: bool,
) -> Result<()> {
    let prompt_conn = connection.clone();
    let spawn_session = Arc::clone(session);
    if let Err(error) = connection.spawn(async move {
        let stop_reason = match Box::pin(execute_prompt_turn(&spawn_session, &prompt_text)).await {
            TurnExecutionResult::Completed { usage, cancelled } => {
                if let Some(usage) = usage {
                    let _ = send_update(
                        &prompt_conn,
                        &spawn_session.id,
                        schema::SessionUpdate::UsageUpdate(schema::UsageUpdate::new(
                            usage.used, usage.size,
                        )),
                    );
                }
                if cancelled {
                    schema::StopReason::Cancelled
                } else {
                    schema::StopReason::EndTurn
                }
            }
            TurnExecutionResult::Cancelled => schema::StopReason::Cancelled,
            TurnExecutionResult::CommandOutput { text } => {
                let _ = send_command_output(&prompt_conn, &spawn_session, text);
                schema::StopReason::EndTurn
            }
            TurnExecutionResult::Failed { error, detail } => {
                if notices_supported {
                    let _ = send_update(
                        &prompt_conn,
                        &spawn_session.id,
                        schema::SessionUpdate::Notice(schema::Notice::new(
                            schema::NoticeSeverity::Error,
                            detail,
                        )),
                    );
                }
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

pub(super) fn spawn_session_bridges(
    connection: &ConnectionTo<Client>,
    session: &Arc<AcpSession>,
    perm_rx: mpsc::UnboundedReceiver<OwnedPermissionRequest>,
    quest_rx: mpsc::UnboundedReceiver<OwnedQuestionRequest>,
    updates_rx: mpsc::UnboundedReceiver<DomainUpdate>,
    options: ReplayOptions,
) {
    spawn_updates_bridge(connection, session, updates_rx, options);
    spawn_permissions_bridge(connection, session, perm_rx);
    spawn_questions_bridge(connection, session, quest_rx);
}

fn spawn_updates_bridge(
    connection: &ConnectionTo<Client>,
    session: &Arc<AcpSession>,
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
}

fn spawn_permissions_bridge(
    connection: &ConnectionTo<Client>,
    session: &Arc<AcpSession>,
    mut perm_rx: mpsc::UnboundedReceiver<OwnedPermissionRequest>,
) {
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
                .kind(v1_tool_kind(request.kind))
                .raw_input(request.raw_input.clone());
            if let Some(details) = &request.details {
                fields = fields.content(vec![schema::ToolCallContent::from(details.clone())]);
            }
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
            let options = v1_permission_options(&request);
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
                            _ => Ok(Answer::Reject),
                        },
                        Err(error) => Err(AnswerError::new(error.to_string())),
                    };
                    settle_responder(&slot, outcome);
                    Ok(())
                });
        }
        Ok(())
    });
}

fn spawn_questions_bridge(
    connection: &ConnectionTo<Client>,
    session: &Arc<AcpSession>,
    mut quest_rx: mpsc::UnboundedReceiver<OwnedQuestionRequest>,
) {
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
                                _ => Ok(QuestionAnswer::Cancelled),
                            },
                            Err(error) => Err(QuestionError::new(error.to_string())),
                        };
                        settle_responder(&slot, answer);
                        Ok(())
                    });
        }
        Ok(())
    });
}

pub(super) fn spawn_catalog_refresh(connection: &ConnectionTo<Client>, session: &Arc<AcpSession>) {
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

pub(super) fn send_update(
    connection: &ConnectionTo<Client>,
    session_id: &str,
    update: schema::SessionUpdate,
) -> Result<()> {
    connection.send_notification(schema::SessionNotification::new(
        session_id.to_owned(),
        update,
    ))
}

pub(super) fn send_command_output(
    connection: &ConnectionTo<Client>,
    session: &AcpSession,
    text: String,
) -> Result<()> {
    send_update(
        connection,
        &session.id,
        schema::SessionUpdate::AgentMessageChunk(schema::ContentChunk::new(
            schema::ContentBlock::Text(schema::TextContent::new(text)),
        )),
    )
}
