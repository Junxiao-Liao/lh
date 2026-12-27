use std::sync::Arc;

use agent_client_protocol::v2::{ConnectionTo, Responder, schema};
use agent_client_protocol::{Client, Result};
use lh_core::api::tools::{Answer, AnswerError, QuestionAnswer, QuestionError};
use tokio::sync::mpsc;

use crate::acp::{
    config_options::to_v2_config_options,
    domain::DomainUpdate,
    elicitation::OwnedQuestionRequest,
    permissions::{OwnedPermissionRequest, answer_from_option_id, v2_permission_options},
    projection::{encode_v2_update, v2_tool_kind},
    question_answers::read_v2_answers,
    question_form::{build_v2_form, form_message},
    runtime::AcpSession,
    service::{
        bridges::settle_responder,
        prompt_ops::{TurnExecutionResult, execute_prompt_turn},
    },
};

pub(super) fn run_inserted_prompt_v2(
    session: &Arc<AcpSession>,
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
                let _ = send_update(
                    &prompt_conn,
                    &spawn_session.id,
                    schema::SessionUpdate::Notice(schema::Notice::new(
                        schema::NoticeSeverity::Error,
                        detail,
                    )),
                );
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

pub(super) fn spawn_session_bridges(
    connection: &ConnectionTo<Client>,
    session: &Arc<AcpSession>,
    perm_rx: mpsc::UnboundedReceiver<OwnedPermissionRequest>,
    quest_rx: mpsc::UnboundedReceiver<OwnedQuestionRequest>,
    updates_rx: mpsc::UnboundedReceiver<DomainUpdate>,
) {
    spawn_updates_bridge(connection, session, updates_rx);
    spawn_permissions_bridge(connection, session, perm_rx);
    spawn_questions_bridge(connection, session, quest_rx);
}

fn spawn_updates_bridge(
    connection: &ConnectionTo<Client>,
    session: &Arc<AcpSession>,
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
            let _ = send_update(
                &perm_conn,
                &perm_session.id,
                schema::SessionUpdate::StateUpdate(schema::StateUpdate::RequiresAction(
                    schema::RequiresActionStateUpdate::new(),
                )),
            );
            let subject = build_permission_subject(&request, seq);
            let options = v2_permission_options(&request);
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

fn build_permission_subject(
    request: &OwnedPermissionRequest,
    seq: u64,
) -> schema::RequestPermissionSubject {
    match &request.command {
        Some(command) => {
            schema::RequestPermissionSubject::Command(schema::CommandPermissionSubject::new(
                command.text.clone(),
                schema::AbsolutePath::new(command.working_directory.clone()),
            ))
        }
        None => {
            let mut update = schema::ToolCallUpdate::new(format!("perm-{seq}"))
                .title(request.title.clone())
                .kind(v2_tool_kind(request.kind))
                .raw_input(request.raw_input.clone());
            if !request.locations.is_empty() {
                update = update.locations(
                    request
                        .locations
                        .iter()
                        .map(|path| {
                            schema::ToolCallLocation::new(schema::AbsolutePath::new(path.clone()))
                        })
                        .collect::<Vec<_>>(),
                );
            }
            schema::RequestPermissionSubject::ToolCall(Box::new(
                schema::ToolCallPermissionSubject::new(update),
            ))
        }
    }
}

pub(super) fn spawn_catalog_refresh(connection: &ConnectionTo<Client>, session: &Arc<AcpSession>) {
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

pub(super) fn send_update(
    connection: &ConnectionTo<Client>,
    session_id: &str,
    update: schema::SessionUpdate,
) -> Result<()> {
    connection.send_notification(schema::UpdateSessionNotification::new(
        session_id.to_owned(),
        update,
    ))
}

pub(super) fn send_command_output(
    connection: &ConnectionTo<Client>,
    session: &AcpSession,
    text: String,
) -> Result<()> {
    let message_id = session.next_message_id("agent-msg");
    send_update(
        connection,
        &session.id,
        schema::SessionUpdate::AgentMessage(schema::AgentMessage::new(message_id).content(vec![
            schema::ContentBlock::Text(schema::TextContent::new(text)),
        ])),
    )
}
