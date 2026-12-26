use std::sync::Arc;

use agent_client_protocol::{
    Client, Error, Result,
    v2::{ConnectionTo, Responder, schema},
};
use tokio::sync::Mutex as AsyncMutex;

use super::{
    V2ConnectionState,
    bridges::{send_update, spawn_catalog_refresh, spawn_session_bridges},
    requested_changes,
};
use crate::acp::{
    capabilities::v2_available_commands,
    config_options::to_v2_config_options,
    domain::DomainUpdate,
    projection::{encode_v2_update, plan_to_domain, project_entries},
    runtime::{AcpHost, AcpSession, OpenedSession},
    service::session_ops::{
        list_sessions_with_cwd, listing_title, open_existing_session, open_forked_session,
        open_new_session,
    },
    strings,
};

pub(super) async fn handle_new_session(
    host: &AcpHost,
    conn_state: &AsyncMutex<V2ConnectionState>,
    request: schema::NewSessionRequest,
    responder: Responder<schema::NewSessionResponse>,
    connection: ConnectionTo<Client>,
) -> Result<()> {
    let changes = match requested_changes(request.system_prompt, request.meta.as_ref()) {
        Ok(changes) => changes,
        Err(error) => return responder.respond_with_error(error),
    };
    let elicitation_supported = conn_state.lock().await.elicitation_supported;
    let opened = match Box::pin(open_new_session(
        host,
        request.cwd.as_ref(),
        elicitation_supported,
        changes,
    ))
    .await
    {
        Ok(opened) => opened,
        Err(error) => return responder.respond_with_error(error),
    };
    let (session_id, config_options, available_commands) =
        finalize_opened_session(opened, &connection, true).await;
    responder.respond(
        schema::NewSessionResponse::new(session_id.clone())
            .config_options(config_options)
            .available_commands(available_commands),
    )?;
    send_idle_state(&connection, &session_id)
}

pub(super) async fn handle_list_sessions(
    host: &AcpHost,
    request: schema::ListSessionsRequest,
    responder: Responder<schema::ListSessionsResponse>,
) -> Result<()> {
    let cwd_filter = request.cwd.as_ref().map(|p| p.as_ref());
    let (resolved_cwd, listings) =
        match list_sessions_with_cwd(host, request.cursor.is_some(), cwd_filter).await {
            Ok(result) => result,
            Err(error) => return responder.respond_with_error(error),
        };
    let cwd = request
        .cwd
        .unwrap_or_else(|| schema::AbsolutePath::new(resolved_cwd));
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

pub(super) async fn handle_resume_session(
    host: &AcpHost,
    conn_state: &AsyncMutex<V2ConnectionState>,
    request: schema::ResumeSessionRequest,
    responder: Responder<schema::ResumeSessionResponse>,
    connection: ConnectionTo<Client>,
) -> Result<()> {
    let changes = match requested_changes(request.system_prompt, request.meta.as_ref()) {
        Ok(changes) => changes,
        Err(error) => return responder.respond_with_error(error),
    };
    let elicitation_supported = conn_state.lock().await.elicitation_supported;
    let replay_requested = match &request.replay_from {
        None => false,
        Some(schema::ReplayFrom::Start(_)) => true,
        Some(_) => {
            return responder.respond_with_error(
                Error::invalid_params()
                    .data(rust_i18n::t!(strings::ERROR_REPLAY_CURSOR).to_string()),
            );
        }
    };
    let opened = match Box::pin(open_existing_session(
        host,
        request.session_id.0.as_ref(),
        request.cwd.as_ref(),
        elicitation_supported,
        changes,
    ))
    .await
    {
        Ok(opened) => opened,
        Err(error) => return responder.respond_with_error(error),
    };
    if replay_requested {
        Box::pin(replay_session_history(host, &opened.session, &connection)).await?;
    }
    let usage = opened.session.usage_snapshot().await;
    let (session_id, config_options, available_commands) =
        finalize_opened_session(opened, &connection, false).await;
    send_update(
        &connection,
        &session_id,
        schema::SessionUpdate::ConfigOptionUpdate(schema::ConfigOptionUpdate::new(
            config_options.clone(),
        )),
    )?;
    send_update(
        &connection,
        &session_id,
        schema::SessionUpdate::AvailableCommandsUpdate(schema::AvailableCommandsUpdate::new(
            available_commands.clone(),
        )),
    )?;
    if let Some(usage) = usage {
        for wire in encode_v2_update(DomainUpdate::Usage(usage)) {
            send_update(&connection, &session_id, wire)?;
        }
    }
    send_idle_state(&connection, &session_id)?;
    responder.respond(
        schema::ResumeSessionResponse::new()
            .config_options(config_options)
            .available_commands(available_commands),
    )
}

async fn replay_session_history(
    host: &AcpHost,
    session: &Arc<AcpSession>,
    connection: &ConnectionTo<Client>,
) -> Result<()> {
    let entries = match session.active_entries().await {
        Ok(entries) => entries,
        Err(error) => {
            let _ = Box::pin(host.close_session(&session.id)).await;
            return Err(error);
        }
    };
    let runner = &session.runner;
    let updates = project_entries(&entries, &runner.project_state(), |name| {
        runner.tool_role(name)
    });
    for domain_update in updates {
        for wire in encode_v2_update(domain_update) {
            if let Err(error) = send_update(connection, &session.id, wire) {
                let _ = Box::pin(host.close_session(&session.id)).await;
                return Err(error);
            }
        }
    }
    if let Ok(plan) = session.active_plan().await
        && !plan.is_empty()
    {
        for wire in encode_v2_update(plan_to_domain(&plan)) {
            send_update(connection, &session.id, wire)?;
        }
    }
    send_update(
        connection,
        &session.id,
        schema::SessionUpdate::ReplayComplete(schema::ReplayComplete::new()),
    )
}

pub(super) async fn handle_fork_session(
    host: &AcpHost,
    conn_state: &AsyncMutex<V2ConnectionState>,
    request: schema::ForkSessionRequest,
    responder: Responder<schema::ForkSessionResponse>,
    connection: ConnectionTo<Client>,
) -> Result<()> {
    let changes = match requested_changes(request.system_prompt, request.meta.as_ref()) {
        Ok(changes) => changes,
        Err(error) => return responder.respond_with_error(error),
    };
    let elicitation_supported = conn_state.lock().await.elicitation_supported;
    let opened = match Box::pin(open_forked_session(
        host,
        request.session_id.0.as_ref(),
        request.cwd.as_ref(),
        elicitation_supported,
        changes,
    ))
    .await
    {
        Ok(opened) => opened,
        Err(error) => return responder.respond_with_error(error),
    };
    let (session_id, config_options, available_commands) =
        finalize_opened_session(opened, &connection, true).await;
    responder.respond(
        schema::ForkSessionResponse::new(session_id.clone())
            .config_options(config_options)
            .available_commands(available_commands),
    )?;
    send_idle_state(&connection, &session_id)
}

async fn finalize_opened_session(
    opened: OpenedSession,
    connection: &ConnectionTo<Client>,
    refresh_empty: bool,
) -> (
    String,
    Vec<schema::SessionConfigOption>,
    Vec<schema::AvailableCommand>,
) {
    let OpenedSession {
        session,
        permissions,
        questions,
        updates,
    } = opened;
    if refresh_empty {
        session.refresh_empty_catalogs_briefly().await;
    }
    let config_options = to_v2_config_options(&session.config_options().await);
    let available_commands =
        v2_available_commands(&session.skill_catalog().await, session.native_delegation);
    let session_id = session.id.clone();
    spawn_session_bridges(connection, &session, permissions, questions, updates);
    spawn_catalog_refresh(connection, &session);
    (session_id, config_options, available_commands)
}

fn send_idle_state(connection: &ConnectionTo<Client>, session_id: &str) -> Result<()> {
    send_update(
        connection,
        session_id,
        schema::SessionUpdate::StateUpdate(schema::StateUpdate::Idle(
            schema::IdleStateUpdate::new(),
        )),
    )
}
