use std::sync::Arc;

use agent_client_protocol::{
    Client, Result,
    v1::{ConnectionTo, Responder, schema},
};
use tokio::sync::Mutex as AsyncMutex;

use super::{
    V1ConnectionState,
    bridges::{send_update, spawn_catalog_refresh, spawn_session_bridges},
    requested_changes,
};
use crate::acp::{
    capabilities::v1_available_commands,
    config_options::{build_v1_mode_state, to_v1_config_options},
    domain::DomainUpdate,
    projection::{ReplayOptions, encode_v1_update, plan_to_domain, project_entries},
    runtime::{AcpHost, AcpSession, OpenedSession},
    service::session_ops::{
        list_sessions_with_cwd, listing_title, open_existing_session, open_forked_session,
        open_new_session,
    },
};

pub(super) async fn handle_new_session(
    host: &AcpHost,
    conn_state: &AsyncMutex<V1ConnectionState>,
    request: schema::NewSessionRequest,
    responder: Responder<schema::NewSessionResponse>,
    connection: ConnectionTo<Client>,
) -> Result<()> {
    let changes = match requested_changes(request.system_prompt, request.meta.as_ref()) {
        Ok(changes) => changes,
        Err(error) => return responder.respond_with_error(error),
    };
    let (elicitation_supported, options) = {
        let state = conn_state.lock().await;
        (state.elicitation_supported, state.replay_options())
    };
    let opened = match Box::pin(open_new_session(
        host,
        &request.cwd,
        elicitation_supported,
        changes,
    ))
    .await
    {
        Ok(opened) => opened,
        Err(error) => return responder.respond_with_error(error),
    };
    let (session_id, modes, config_options, available_commands) =
        finalize_opened_session(opened, &connection, options, true).await;
    responder.respond(
        schema::NewSessionResponse::new(session_id.clone())
            .modes(modes)
            .config_options(config_options),
    )?;
    send_update(
        &connection,
        &session_id,
        schema::SessionUpdate::AvailableCommandsUpdate(schema::AvailableCommandsUpdate::new(
            available_commands,
        )),
    )
}

pub(super) async fn handle_list_sessions(
    host: &AcpHost,
    request: schema::ListSessionsRequest,
    responder: Responder<schema::ListSessionsResponse>,
) -> Result<()> {
    let (cwd, listings) = match list_sessions_with_cwd(
        host,
        request.cursor.is_some(),
        request.cwd.as_deref(),
    )
    .await
    {
        Ok(result) => result,
        Err(error) => return responder.respond_with_error(error),
    };
    let sessions = listings
        .into_iter()
        .map(|item| {
            let mut info = schema::SessionInfo::new(item.id.as_str().to_owned(), cwd.clone());
            if let Some(title) = listing_title(&item) {
                info = info.title(title);
            }
            info
        })
        .collect();
    responder.respond(schema::ListSessionsResponse::new(sessions))
}

pub(super) async fn handle_load_session(
    host: &AcpHost,
    conn_state: &AsyncMutex<V1ConnectionState>,
    request: schema::LoadSessionRequest,
    responder: Responder<schema::LoadSessionResponse>,
    connection: ConnectionTo<Client>,
) -> Result<()> {
    let changes = match requested_changes(request.system_prompt, request.meta.as_ref()) {
        Ok(changes) => changes,
        Err(error) => return responder.respond_with_error(error),
    };
    let (elicitation_supported, options) = {
        let state = conn_state.lock().await;
        (state.elicitation_supported, state.replay_options())
    };
    let opened = match Box::pin(open_existing_session(
        host,
        request.session_id.0.as_ref(),
        &request.cwd,
        elicitation_supported,
        changes,
    ))
    .await
    {
        Ok(opened) => opened,
        Err(error) => return responder.respond_with_error(error),
    };
    let entries = match opened.session.active_entries().await {
        Ok(entries) => entries,
        Err(error) => {
            let _ = Box::pin(host.close_session(&opened.session.id)).await;
            return responder.respond_with_error(error);
        }
    };
    let runner = &opened.session.runner;
    let updates = project_entries(&entries, &runner.project_state(), |name| {
        runner.tool_role(name)
    });
    for domain_update in updates {
        for wire in encode_v1_update(domain_update, &options, true) {
            if let Err(error) = send_update(&connection, &opened.session.id, wire) {
                let _ = Box::pin(host.close_session(&opened.session.id)).await;
                return Err(error);
            }
        }
    }
    send_plan_and_usage(&connection, &opened.session, &options, true).await?;
    let (session_id, modes, config_options, available_commands) =
        finalize_opened_session(opened, &connection, options, false).await;
    send_update(
        &connection,
        &session_id,
        schema::SessionUpdate::AvailableCommandsUpdate(schema::AvailableCommandsUpdate::new(
            available_commands,
        )),
    )?;
    responder.respond(
        schema::LoadSessionResponse::new()
            .modes(modes)
            .config_options(config_options),
    )
}

pub(super) async fn handle_resume_session(
    host: &AcpHost,
    conn_state: &AsyncMutex<V1ConnectionState>,
    request: schema::ResumeSessionRequest,
    responder: Responder<schema::ResumeSessionResponse>,
    connection: ConnectionTo<Client>,
) -> Result<()> {
    let changes = match requested_changes(request.system_prompt, request.meta.as_ref()) {
        Ok(changes) => changes,
        Err(error) => return responder.respond_with_error(error),
    };
    let (elicitation_supported, options) = {
        let state = conn_state.lock().await;
        (state.elicitation_supported, state.replay_options())
    };
    let opened = match Box::pin(open_existing_session(
        host,
        request.session_id.0.as_ref(),
        &request.cwd,
        elicitation_supported,
        changes,
    ))
    .await
    {
        Ok(opened) => opened,
        Err(error) => return responder.respond_with_error(error),
    };
    send_plan_and_usage(&connection, &opened.session, &options, false).await?;
    let (session_id, modes, config_options, available_commands) =
        finalize_opened_session(opened, &connection, options, false).await;
    send_update(
        &connection,
        &session_id,
        schema::SessionUpdate::AvailableCommandsUpdate(schema::AvailableCommandsUpdate::new(
            available_commands,
        )),
    )?;
    responder.respond(
        schema::ResumeSessionResponse::new()
            .modes(modes)
            .config_options(config_options),
    )
}

pub(super) async fn handle_fork_session(
    host: &AcpHost,
    conn_state: &AsyncMutex<V1ConnectionState>,
    request: schema::ForkSessionRequest,
    responder: Responder<schema::ForkSessionResponse>,
    connection: ConnectionTo<Client>,
) -> Result<()> {
    let changes = match requested_changes(request.system_prompt, request.meta.as_ref()) {
        Ok(changes) => changes,
        Err(error) => return responder.respond_with_error(error),
    };
    let (elicitation_supported, options) = {
        let state = conn_state.lock().await;
        (state.elicitation_supported, state.replay_options())
    };
    let opened = match Box::pin(open_forked_session(
        host,
        request.session_id.0.as_ref(),
        &request.cwd,
        elicitation_supported,
        changes,
    ))
    .await
    {
        Ok(opened) => opened,
        Err(error) => return responder.respond_with_error(error),
    };
    let (session_id, modes, config_options, available_commands) =
        finalize_opened_session(opened, &connection, options, true).await;
    responder.respond(
        schema::ForkSessionResponse::new(session_id.clone())
            .modes(modes)
            .config_options(config_options),
    )?;
    send_update(
        &connection,
        &session_id,
        schema::SessionUpdate::AvailableCommandsUpdate(schema::AvailableCommandsUpdate::new(
            available_commands,
        )),
    )
}

async fn finalize_opened_session(
    opened: OpenedSession,
    connection: &ConnectionTo<Client>,
    options: ReplayOptions,
    refresh_empty: bool,
) -> (
    String,
    schema::SessionModeState,
    Vec<schema::SessionConfigOption>,
    Vec<schema::AvailableCommand>,
) {
    let OpenedSession {
        session,
        permissions,
        questions,
        updates,
    } = opened;
    let modes = build_v1_mode_state(session.current_mode(), cfg!(feature = "bundled"));
    if refresh_empty {
        session.refresh_empty_catalogs_briefly().await;
    }
    let config_options = to_v1_config_options(&session.config_options().await);
    let available_commands =
        v1_available_commands(&session.skill_catalog().await, session.native_delegation);
    let session_id = session.id.clone();
    spawn_session_bridges(
        connection,
        &session,
        permissions,
        questions,
        updates,
        options,
    );
    spawn_catalog_refresh(connection, &session);
    (session_id, modes, config_options, available_commands)
}

async fn send_plan_and_usage(
    connection: &ConnectionTo<Client>,
    session: &Arc<AcpSession>,
    options: &ReplayOptions,
    include_usage: bool,
) -> Result<()> {
    if let Ok(plan) = session.active_plan().await
        && !plan.is_empty()
    {
        for wire in encode_v1_update(plan_to_domain(&plan), options, true) {
            send_update(connection, &session.id, wire)?;
        }
    }
    if include_usage && let Some(usage) = session.usage_snapshot().await {
        for wire in encode_v1_update(DomainUpdate::Usage(usage), options, false) {
            send_update(connection, &session.id, wire)?;
        }
    }
    Ok(())
}
