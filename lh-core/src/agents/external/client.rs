//! The ACP client runner: one adapter host process per active external
//! child, spawned and supervised by the SDK, negotiated v2-preferred with
//! v1 fallback by response shape. The adapter never runs inside the session
//! guest; its credentials come from the entry's env, never lh's store.

use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};

use agent_client_protocol::{
    AcpAgent, AcpAgentConfig, Agent, Client, ConnectTo, Error, v1, v2,
};
use rust_i18n::t;

use crate::{
    entry_tree::EntryOrdinal,
    session_events::TaskState,
    store::SessionId,
    tools::{
        Action, ApprovalGate, Decision, ExternalPermissionAction, tasks::current_timestamp,
    },
};

use super::{
    ExternalEntry,
    permission_mapping::{
        select_option_id, v1_option_kind, v1_subject, v2_option_kind, v2_subject,
    },
    strings::{ADAPTER_ENDED, CHILD_FAILED},
    turn::{TurnCollector, TurnFacts, drive_v1, drive_v2},
};

pub struct ExternalTurnRequest {
    pub entry: ExternalEntry,
    pub workspace_root: PathBuf,
    pub task: String,
    /// The harness's native session id from a previous run; a continuation
    /// reattaches through the negotiated version's load/resume path.
    pub native_session_id: Option<String>,
    pub child_id: SessionId,
    pub call_entry: EntryOrdinal,
    pub gate: Arc<ApprovalGate>,
    pub interrupt: Arc<AtomicBool>,
    /// Receives the native session id as soon as the harness session opens.
    pub native_id: tokio::sync::watch::Sender<Option<String>>,
}

pub struct ExternalTurnOutput {
    pub state: TaskState,
    pub report: String,
}

impl Clone for ExternalTurnOutput {
    fn clone(&self) -> Self {
        Self {
            state: self.state,
            report: self.report.clone(),
        }
    }
}

struct TurnContext {
    facts: TurnFacts,
    entry_name: String,
    child_id: SessionId,
    call_entry: EntryOrdinal,
    gate: Arc<ApprovalGate>,
    outcome: tokio::sync::watch::Sender<Option<ExternalTurnOutput>>,
}

/// Runs one external child turn. The adapter process lives only for this
/// call: an idle child holds no process. Every failure fails closed with the
/// partial report, never an invented completion.
pub async fn run_turn(request: ExternalTurnRequest) -> ExternalTurnOutput {
    let (outcome, mut outcome_receiver) = tokio::sync::watch::channel(None);
    let context = Arc::new(TurnContext {
        facts: TurnFacts {
            workspace_root: request.workspace_root,
            task: request.task,
            native_session_id: request.native_session_id,
            interrupt: request.interrupt,
            collector: Arc::new(TurnCollector::new()),
            native_id: request.native_id,
        },
        entry_name: request.entry.name.clone(),
        child_id: request.child_id,
        call_entry: request.call_entry,
        gate: request.gate,
        outcome,
    });
    let config = adapter_config(&request.entry);
    let v1_context = Arc::clone(&context);
    let v2_context = Arc::clone(&context);
    let connection = Client
        .protocol_connector()
        .with_v1(move || ExternalClientV1(Arc::clone(&v1_context)))
        .with_v2(move || ExternalClientV2(Arc::clone(&v2_context)))
        .connect_to(move || AcpAgent::new(config.clone()));
    let connection_result = connection.await;
    if let Some(output) = outcome_receiver.borrow_and_update().clone() {
        return output;
    }
    let reason = match connection_result {
        Err(error) => error.to_string(),
        Ok(()) => t!(ADAPTER_ENDED).to_string(),
    };
    ExternalTurnOutput {
        state: TaskState::Failed,
        report: t!(CHILD_FAILED, reason = reason.as_str()).to_string(),
    }
}

fn adapter_config(entry: &ExternalEntry) -> AcpAgentConfig {
    AcpAgentConfig::new(entry.command.clone())
        .args(entry.args.clone())
        .envs(entry.env.clone())
}

struct ExternalClientV1(Arc<TurnContext>);

impl ConnectTo<Agent> for ExternalClientV1 {
    async fn connect_to(self, agent: impl ConnectTo<Client>) -> Result<(), Error> {
        let context = self.0;
        let updates = Arc::clone(&context);
        let permissions = Arc::clone(&context);
        Client
            .v1()
            .name("lh")
            .on_receive_notification(
                async move |notification: v1::schema::SessionNotification, _connection| {
                    updates.facts.collector.apply_v1(&notification.update);
                    Ok(())
                },
                agent_client_protocol::on_receive_notification!(),
            )
            .on_receive_request(
                async move |request: v1::schema::RequestPermissionRequest, responder, _connection| {
                    let (title, description) = v1_subject(&request);
                    let allow = permissions
                        .authorize(title, description)
                        .await;
                    let owned_options: Vec<_> = request
                        .options
                        .iter()
                        .map(|option| {
                            (
                                v1_option_kind(&option.kind),
                                option.option_id.0.to_string(),
                            )
                        })
                        .collect();
                    let options: Vec<_> = owned_options
                        .iter()
                        .map(|(kind, id)| (*kind, id.as_str()))
                        .collect();
                    let selected = select_option_id(allow, &options).map(str::to_owned);
                    let outcome = match selected {
                        Some(option_id) => v1::schema::RequestPermissionOutcome::Selected(
                            v1::schema::SelectedPermissionOutcome::new(option_id),
                        ),
                        None => v1::schema::RequestPermissionOutcome::Cancelled,
                    };
                    responder.respond(v1::schema::RequestPermissionResponse::new(outcome))
                },
                agent_client_protocol::on_receive_request!(),
            )
            .connect_with(agent, async move |connection| {
                let output = drive_v1(connection, &context.facts)
                    .await
                    .unwrap_or_else(|error| failed_output(&context, error));
                let _ = context.outcome.send(Some(output));
                Ok(())
            })
            .await
    }
}

struct ExternalClientV2(Arc<TurnContext>);

impl ConnectTo<Agent> for ExternalClientV2 {
    async fn connect_to(self, agent: impl ConnectTo<Client>) -> Result<(), Error> {
        let context = self.0;
        let updates = Arc::clone(&context);
        let permissions = Arc::clone(&context);
        Client
            .v2()
            .name("lh")
            .on_receive_notification(
                async move |notification: v2::schema::UpdateSessionNotification, _connection| {
                    updates.facts.collector.apply_v2(&notification.update);
                    Ok(())
                },
                agent_client_protocol::on_receive_notification!(),
            )
            .on_receive_request(
                async move |request: v2::schema::RequestPermissionRequest, responder, _connection| {
                    let (title, description) = v2_subject(&request);
                    let allow = permissions
                        .authorize(title, description)
                        .await;
                    let owned_options: Vec<_> = request
                        .options
                        .iter()
                        .map(|option| {
                            (
                                v2_option_kind(&option.kind),
                                option.option_id.0.to_string(),
                            )
                        })
                        .collect();
                    let options: Vec<_> = owned_options
                        .iter()
                        .map(|(kind, id)| (*kind, id.as_str()))
                        .collect();
                    let selected = select_option_id(allow, &options).map(str::to_owned);
                    let outcome = match selected {
                        Some(option_id) => v2::schema::RequestPermissionOutcome::Selected(
                            v2::schema::SelectedPermissionOutcome::new(option_id),
                        ),
                        None => v2::schema::RequestPermissionOutcome::Cancelled(
                            v2::schema::CancelledPermissionOutcome::new(),
                        ),
                    };
                    responder.respond(v2::schema::RequestPermissionResponse::new(outcome))
                },
                agent_client_protocol::on_receive_request!(),
            )
            .connect_with(agent, async move |connection| {
                let output = drive_v2(connection, &context.facts)
                    .await
                    .unwrap_or_else(|error| failed_output(&context, error));
                let _ = context.outcome.send(Some(output));
                Ok(())
            })
            .await
    }
}

impl TurnContext {
    /// Routes one harness permission request through the parent gate. The
    /// gate's mode transforms apply; no grant is stored for foreign options.
    async fn authorize(&self, title: String, description: String) -> bool {
        let action = Action::ExternalPermission(ExternalPermissionAction {
            agent: self.entry_name.clone(),
            child_id: self.child_id.clone(),
            title,
            description,
        });
        matches!(
            self.gate
                .approver()
                .authorize(&action, self.call_entry, current_timestamp())
                .await,
            Decision::Allowed { .. }
        )
    }
}

fn failed_output(context: &TurnContext, error: Error) -> ExternalTurnOutput {
    let report = context.facts.collector.report();
    let reason = error.to_string();
    ExternalTurnOutput {
        state: TaskState::Failed,
        report: if report.is_empty() {
            t!(CHILD_FAILED, reason = reason.as_str()).to_string()
        } else {
            format!(
                "{report}\n{}",
                t!(CHILD_FAILED, reason = reason.as_str())
            )
        },
    }
}