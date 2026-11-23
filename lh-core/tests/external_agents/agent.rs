//! The fixture ACP agent: the test binary re-execs itself in this mode and
//! speaks ACP over its own stdio. Profiles select the negotiated version,
//! the reattach capabilities, the permission options and the failure shape.

use std::sync::{Arc, Mutex};

use agent_client_protocol::{Agent, Client, ConnectTo, Stdio, v1, v2};

#[derive(Default)]
struct State {
    cancelled: bool,
}

pub async fn run(profile: &str) {
    if let Ok(path) = std::env::var("LH_TEST_AGENT_PIDFILE") {
        let _ = std::fs::write(path, std::process::id().to_string());
    }
    let profile: &'static str = match profile {
        "v1" => "v1",
        "v1-load" => "v1-load",
        "v1-no-reattach" => "v1-no-reattach",
        "reject-only" => "reject-only",
        "die" => "die",
        "silent" => "silent",
        _ => "v2",
    };
    let state = Arc::new(Mutex::new(State::default()));
    let router = Agent.protocol_router();
    let router = match profile {
        "v1" | "v1-load" | "v1-no-reattach" => {
            router.with_v1(v1_implementation(profile, Arc::clone(&state)))
        }
        _ => router
            .with_v1(v1_implementation(profile, Arc::clone(&state)))
            .with_v2(v2_implementation(profile, state)),
    };
    let _ = router.connect_to(Stdio::new()).await;
}

fn marker() -> String {
    std::env::var("LH_TEST_MARKER").unwrap_or_default()
}

fn report_text(prompt: &str, session_id: &str, suffix: &str) -> String {
    format!(
        "report: {prompt} | session={session_id} | marker={} {suffix}",
        marker()
    )
}

fn prompt_text(blocks: &[v1::schema::ContentBlock]) -> String {
    blocks
        .iter()
        .map(|block| match block {
            v1::schema::ContentBlock::Text(text) => text.text.clone(),
            _ => String::new(),
        })
        .collect()
}

fn asks_permission(profile: &str) -> bool {
    !matches!(profile, "silent" | "die")
}

fn v1_options(profile: &str) -> Vec<v1::schema::PermissionOption> {
    use v1::schema::{PermissionOption, PermissionOptionKind as Kind};
    if profile == "reject-only" {
        vec![
            PermissionOption::new("deny-once", "deny once", Kind::RejectOnce),
            PermissionOption::new("deny-always", "deny always", Kind::RejectAlways),
        ]
    } else {
        vec![
            PermissionOption::new("allow-once", "allow once", Kind::AllowOnce),
            PermissionOption::new("allow-always", "allow always", Kind::AllowAlways),
            PermissionOption::new("deny-once", "deny once", Kind::RejectOnce),
        ]
    }
}

fn v1_implementation(
    profile: &'static str,
    state: Arc<Mutex<State>>,
) -> impl ConnectTo<Client> {
    let reattach = profile != "v1-no-reattach";
    let resume = reattach && profile != "v1-load";
    let cancel_state = Arc::clone(&state);
    let prompt_state = state;
    Agent
        .v1()
        .name("lh-fixture-agent")
        .on_receive_request(
            async move |request: v1::schema::InitializeRequest, responder, _connection| {
                let capabilities = v1::schema::AgentCapabilities::new()
                    .load_session(reattach)
                    .session_capabilities(
                        v1::schema::SessionCapabilities::new().resume(
                            resume.then(v1::schema::SessionResumeCapabilities::new),
                        ),
                    );
                responder.respond(
                    v1::schema::InitializeResponse::new(request.protocol_version)
                        .agent_capabilities(capabilities),
                )
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |_request: v1::schema::NewSessionRequest, responder, _connection| {
                responder.respond(v1::schema::NewSessionResponse::new("native-1"))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: v1::schema::LoadSessionRequest, responder, connection| {
                let _ = connection.send_notification(v1::schema::SessionNotification::new(
                    request.session_id.clone(),
                    v1::schema::SessionUpdate::AgentMessageChunk(
                        v1::schema::ContentChunk::new(v1::schema::ContentBlock::Text(
                            v1::schema::TextContent::new("replay-history "),
                        )),
                    ),
                ));
                responder.respond(v1::schema::LoadSessionResponse::new())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |_request: v1::schema::ResumeSessionRequest, responder, _connection| {
                responder.respond(v1::schema::ResumeSessionResponse::new())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: v1::schema::PromptRequest, responder, connection| {
                // The SDK dispatches handlers inline in one actor loop, so a
                // handler that awaits its own request's response deadlocks
                // the connection; the turn runs as a spawned task instead.
                let turn_state = Arc::clone(&cancel_state);
                tokio::spawn(async move {
                let prompt = prompt_text(&request.prompt);
                let session_id = request.session_id.clone();
                let mut suffix = String::new();
                let mut stop = v1::schema::StopReason::EndTurn;
                if asks_permission(profile) {
                    let tool_call = v1::schema::ToolCallUpdate::new(
                        "tc-1",
                        v1::schema::ToolCallUpdateFields::new()
                            .title("run the fixture command"),
                    );
                    let outcome = connection
                        .send_request(v1::schema::RequestPermissionRequest::new(
                            session_id.clone(),
                            tool_call,
                            v1_options(profile),
                        ))
                        .block_task()
                        .await;
                    match outcome {
                        Ok(response) => match response.outcome {
                            v1::schema::RequestPermissionOutcome::Selected(selected) => {
                                let id = selected.option_id.0.to_string();
                                if id.starts_with("deny") {
                                    suffix = format!("| denied={id}");
                                    stop = v1::schema::StopReason::Cancelled;
                                } else {
                                    suffix = format!("| approved={id}");
                                }
                            }
                            v1::schema::RequestPermissionOutcome::Cancelled => {
                                suffix = "| cancelled".to_owned();
                                stop = v1::schema::StopReason::Cancelled;
                            }
                            _ => {
                                suffix = "| unknown-outcome".to_owned();
                                stop = v1::schema::StopReason::Cancelled;
                            }
                        },
                        Err(_) => {
                            stop = v1::schema::StopReason::Cancelled;
                        }
                    }
                }
                if profile == "die" {
                    std::process::exit(0);
                }
                if turn_state.lock().unwrap().cancelled {
                    stop = v1::schema::StopReason::Cancelled;
                }
                let text = report_text(&prompt, session_id.0.as_ref(), &suffix);
                let _ = connection.send_notification(v1::schema::SessionNotification::new(
                    session_id,
                    v1::schema::SessionUpdate::AgentMessageChunk(
                        v1::schema::ContentChunk::new(v1::schema::ContentBlock::Text(
                            v1::schema::TextContent::new(text),
                        )),
                    ),
                ));
                let _ = responder.respond(v1::schema::PromptResponse::new(stop));
                });
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_notification(
            async move |_notification: v1::schema::CancelNotification, _connection| {
                prompt_state.lock().unwrap().cancelled = true;
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
}

fn v2_options(profile: &str) -> Vec<v2::schema::PermissionOption> {
    use v2::schema::{PermissionOption, PermissionOptionKind as Kind};
    if profile == "reject-only" {
        vec![
            PermissionOption::new("deny-once", "deny once", Kind::RejectOnce),
            PermissionOption::new("deny-always", "deny always", Kind::RejectAlways),
        ]
    } else {
        vec![
            PermissionOption::new("allow-once", "allow once", Kind::AllowOnce),
            PermissionOption::new("allow-always", "allow always", Kind::AllowAlways),
            PermissionOption::new("deny-once", "deny once", Kind::RejectOnce),
        ]
    }
}

fn v2_implementation(profile: &'static str, state: Arc<Mutex<State>>) -> impl ConnectTo<Client> {
    let prompt_state = Arc::clone(&state);
    let cancel_state = state;
    Agent
        .v2()
        .name("lh-fixture-agent")
        .on_receive_request(
            async move |request: v2::schema::InitializeRequest, responder, _connection| {
                responder.respond(
                    v2::schema::InitializeResponse::new(
                        request.protocol_version,
                        v2::schema::Implementation::new("lh-fixture-agent", "0"),
                    )
                    .capabilities(
                        v2::schema::AgentCapabilities::new()
                            .session(v2::schema::SessionCapabilities::new()),
                    ),
                )
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |_request: v2::schema::NewSessionRequest, responder, _connection| {
                responder.respond(v2::schema::NewSessionResponse::new("native-1"))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |_request: v2::schema::ResumeSessionRequest, responder, _connection| {
                responder.respond(v2::schema::ResumeSessionResponse::new())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: v2::schema::PromptRequest, responder, connection| {
                let prompt = request
                    .prompt
                    .iter()
                    .map(|block| match block {
                        v2::schema::ContentBlock::Text(text) => text.text.clone(),
                        _ => String::new(),
                    })
                    .collect::<String>();
                let session_id = request.session_id.clone();
                responder.respond(v2::schema::PromptResponse::new("m-1"))?;
                let state = Arc::clone(&prompt_state);
                tokio::spawn(async move {
                    let notify = |update: v2::schema::SessionUpdate| {
                        let _ = connection.send_notification(
                            v2::schema::UpdateSessionNotification::new(
                                session_id.clone(),
                                update,
                            ),
                        );
                    };
                    notify(v2::schema::SessionUpdate::StateUpdate(
                        v2::schema::StateUpdate::Running(v2::schema::RunningStateUpdate::new()),
                    ));
                    if profile == "die" {
                        std::process::exit(0);
                    }
                    let mut suffix = String::new();
                    let mut stop = v2::schema::StopReason::EndTurn;
                    if asks_permission(profile) {
                        let outcome = connection
                            .send_request(v2::schema::RequestPermissionRequest::new(
                                session_id.clone(),
                                "run the fixture command",
                                v2_options(profile),
                            ))
                            .block_task()
                            .await;
                        match outcome {
                            Ok(response) => match response.outcome {
                                v2::schema::RequestPermissionOutcome::Selected(selected) => {
                                    let id = selected.option_id.0.to_string();
                                    if id.starts_with("deny") {
                                        suffix = format!("| denied={id}");
                                        stop = v2::schema::StopReason::Cancelled;
                                    } else {
                                        suffix = format!("| approved={id}");
                                    }
                                }
                                v2::schema::RequestPermissionOutcome::Cancelled(_) => {
                                    suffix = "| cancelled".to_owned();
                                    stop = v2::schema::StopReason::Cancelled;
                                }
                                _ => {
                                    suffix = "| unknown-outcome".to_owned();
                                    stop = v2::schema::StopReason::Cancelled;
                                }
                            },
                            Err(_) => {
                                stop = v2::schema::StopReason::Cancelled;
                            }
                        }
                    }
                    if state.lock().unwrap().cancelled {
                        stop = v2::schema::StopReason::Cancelled;
                    }
                    let text = report_text(&prompt, session_id.0.as_ref(), &suffix);
                    notify(v2::schema::SessionUpdate::AgentMessageChunk(
                        v2::schema::ContentChunk::new(text.into(), "m-1"),
                    ));
                    notify(v2::schema::SessionUpdate::StateUpdate(
                        v2::schema::StateUpdate::Idle(
                            v2::schema::IdleStateUpdate::new().stop_reason(stop),
                        ),
                    ));
                });
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_notification(
            async move |_notification: v2::schema::CancelSessionNotification, _connection| {
                cancel_state.lock().unwrap().cancelled = true;
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
}