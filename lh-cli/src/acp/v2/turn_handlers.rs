use agent_client_protocol::{
    Client, Error, Result,
    v2::{ConnectionTo, Responder, schema},
};

use super::bridges::{run_inserted_prompt_v2, send_command_output, send_update};
use crate::acp::{
    config_options::to_v2_config_options,
    runtime::{AcpHost, PromptSlot, SteerOutcome},
    service::{
        prompt_ops::{extract_prompt_text, steer_session_prompt},
        session_ops::apply_config_option,
    },
    strings,
};

#[derive(
    Debug, Clone, serde::Serialize, serde::Deserialize, agent_client_protocol::JsonRpcRequest,
)]
#[request(method = "session/steer", response = SteerSessionResponse)]
pub(super) struct SteerSessionRequest {
    #[serde(rename = "sessionId")]
    session_id: String,
    prompt: Vec<schema::ContentBlock>,
}

#[derive(
    Debug, Clone, serde::Serialize, serde::Deserialize, agent_client_protocol::JsonRpcResponse,
)]
pub(super) struct SteerSessionResponse {
    accepted: bool,
    mode: String,
}

fn extract_prompt_text_v2(blocks: &[schema::ContentBlock]) -> Result<String> {
    extract_prompt_text(blocks, |block| match block {
        schema::ContentBlock::Text(text) => Some(text.text.clone()),
        schema::ContentBlock::ResourceLink(link) => Some(link.uri.clone()),
        _ => None,
    })
}

pub(super) async fn handle_set_config_option(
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
            return responder.respond_with_error(
                Error::invalid_params()
                    .data(rust_i18n::t!(strings::ERROR_SELECT_OPTION_EXPECTED).to_string()),
            );
        }
    };
    if let Err(error) = apply_config_option(&session, request.config_id.0.as_ref(), value).await {
        return responder.respond_with_error(error);
    }
    let updated = to_v2_config_options(&session.config_options().await);
    responder.respond(schema::SetSessionConfigOptionResponse::new(updated.clone()))?;
    send_update(
        &connection,
        &session.id,
        schema::SessionUpdate::ConfigOptionUpdate(schema::ConfigOptionUpdate::new(updated)),
    )
}

pub(super) async fn handle_steer(
    host: &AcpHost,
    request: SteerSessionRequest,
    responder: Responder<SteerSessionResponse>,
    connection: ConnectionTo<Client>,
) -> Result<()> {
    let prompt_text = match extract_prompt_text_v2(&request.prompt) {
        Ok(text) => text,
        Err(error) => return responder.respond_with_error(error),
    };
    match steer_session_prompt(host, &request.session_id, &prompt_text).await {
        Ok((_, SteerOutcome::Idle)) => responder.respond(SteerSessionResponse {
            accepted: false,
            mode: "idle".to_owned(),
        }),
        Ok((session, outcome)) => {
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
            if let SteerOutcome::Answered { text } = outcome
                && let Err(error) = send_command_output(&connection, &session, text)
            {
                return responder.respond_with_error(error);
            }
            responder.respond(SteerSessionResponse {
                accepted: true,
                mode: "steered".to_owned(),
            })
        }
        Err(error) => responder.respond_with_error(error),
    }
}

pub(super) async fn handle_prompt(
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
        PromptSlot::Immediate => run_inserted_prompt_v2(
            &session,
            prompt_text,
            request.prompt,
            responder,
            &connection,
        ),
        PromptSlot::Held {
            ticket,
            cancel_epoch,
        } => {
            let held_conn = connection.clone();
            let _ = connection.spawn(async move {
                match session.wait_for_turn_slot(ticket, cancel_epoch).await {
                    Ok(()) => {
                        let _ = run_inserted_prompt_v2(
                            &session,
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
