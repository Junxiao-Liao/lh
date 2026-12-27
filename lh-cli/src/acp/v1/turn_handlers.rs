use agent_client_protocol::{
    Client, Error, Result,
    v1::{ConnectionTo, Responder, schema},
};
use tokio::sync::Mutex as AsyncMutex;

use super::{
    V1ConnectionState,
    bridges::{send_command_output, send_update, spawn_prompt_v1},
};
use crate::acp::{
    config_options::to_v1_config_options,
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
#[request(method = "session/set_model", response = SetSessionModelResponse)]
pub(super) struct SetSessionModelRequest {
    #[serde(rename = "sessionId")]
    session_id: String,
    #[serde(rename = "modelId")]
    model_id: String,
}

#[derive(
    Debug, Clone, serde::Serialize, serde::Deserialize, agent_client_protocol::JsonRpcResponse,
)]
pub(super) struct SetSessionModelResponse {}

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

fn extract_prompt_text_v1(blocks: &[schema::ContentBlock]) -> Result<String> {
    extract_prompt_text(blocks, |block| match block {
        schema::ContentBlock::Text(text) => Some(text.text.clone()),
        schema::ContentBlock::ResourceLink(link) => Some(link.uri.clone()),
        _ => None,
    })
}

pub(super) async fn handle_set_mode(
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
    let options = to_v1_config_options(&session.config_options().await);
    responder.respond(schema::SetSessionModeResponse::new())?;
    let _ = send_update(
        &connection,
        &session.id,
        schema::SessionUpdate::CurrentModeUpdate(schema::CurrentModeUpdate::new(
            mode.as_str().to_owned(),
        )),
    );
    let _ = send_update(
        &connection,
        &session.id,
        schema::SessionUpdate::ConfigOptionUpdate(schema::ConfigOptionUpdate::new(options)),
    );
    Ok(())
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
        schema::SessionConfigOptionValue::ValueId { value } => value.0.as_ref(),
        _ => {
            return responder.respond_with_error(
                Error::invalid_params()
                    .data(rust_i18n::t!(strings::ERROR_SELECT_OPTION_EXPECTED).to_string()),
            );
        }
    };
    match apply_config_option(&session, request.config_id.0.as_ref(), value).await {
        Ok(Some(mode)) => {
            let _ = send_update(
                &connection,
                &session.id,
                schema::SessionUpdate::CurrentModeUpdate(schema::CurrentModeUpdate::new(
                    mode.as_str().to_owned(),
                )),
            );
        }
        Ok(None) => {}
        Err(error) => return responder.respond_with_error(error),
    }
    let updated = to_v1_config_options(&session.config_options().await);
    responder.respond(schema::SetSessionConfigOptionResponse::new(updated.clone()))?;
    send_update(
        &connection,
        &session.id,
        schema::SessionUpdate::ConfigOptionUpdate(schema::ConfigOptionUpdate::new(updated)),
    )
}

pub(super) async fn handle_set_model(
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
    )
}

pub(super) async fn handle_steer(
    host: &AcpHost,
    request: SteerSessionRequest,
    responder: Responder<SteerSessionResponse>,
    connection: ConnectionTo<Client>,
) -> Result<()> {
    let prompt_text = match extract_prompt_text_v1(&request.prompt) {
        Ok(text) => text,
        Err(error) => return responder.respond_with_error(error),
    };
    match steer_session_prompt(host, &request.session_id, &prompt_text).await {
        Ok((_, SteerOutcome::Idle)) => responder.respond(SteerSessionResponse {
            accepted: false,
            mode: "idle".to_owned(),
        }),
        Ok((session, outcome)) => {
            if let Err(error) = send_update(
                &connection,
                &session.id,
                schema::SessionUpdate::UserMessageChunk(schema::ContentChunk::new(
                    schema::ContentBlock::Text(schema::TextContent::new(prompt_text)),
                )),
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
        PromptSlot::Immediate => spawn_prompt_v1(
            &session,
            prompt_text,
            responder,
            &connection,
            notices_supported,
        ),
        PromptSlot::Held {
            ticket,
            cancel_epoch,
        } => {
            let held_conn = connection.clone();
            let _ = connection.spawn(async move {
                match session.wait_for_turn_slot(ticket, cancel_epoch).await {
                    Ok(()) => {
                        let _ = spawn_prompt_v1(
                            &session,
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
