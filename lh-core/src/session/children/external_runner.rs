//! Drives one external harness child: opens its database under its own
//! ownership, records the brief, runs the ACP client turn against the host
//! adapter and records the report and native session id. The harness owns
//! its transcript and model; the lh child session keeps the brief, report,
//! status and native id, and usage stays unavailable when the harness
//! reports no token telemetry.

use std::sync::{Arc, atomic::AtomicBool};

use crate::{
    agents::{ChildRunRecord, ChildRuns, ChildSpawnRequest, external, resolve_backend},
    entry_tree::{EntryKind, EntryTree, text_payload},
    session::{Session, TITLE_LIMIT},
    session_events::TaskState,
    store::{SessionId, TimestampMs},
};

use super::child_runner::{ChildAssembly, ChildRunOutput};

pub async fn run(
    assembly: &ChildAssembly,
    request: &ChildSpawnRequest,
    child_id: &SessionId,
    interrupt: Arc<AtomicBool>,
    now: TimestampMs,
) -> ChildRunOutput {
    let configuration = assembly.configuration.get();
    let Some(entry) = resolve_backend(&configuration)
        .external_entry(&request.agent)
        .cloned()
    else {
        return failed(format!("unknown external agent {}", request.agent), None);
    };
    let sessions_directory = crate::project_state::sessions_directory(&assembly.workspace_root);
    let database = match (assembly.opener)(child_id.clone(), now).await {
        Ok(database) => database,
        Err(error) => return failed(error.to_string(), None),
    };
    let _ownership = match crate::session::SessionOwnership::acquire(
        sessions_directory.join(format!("{}.db", child_id.as_str())),
    ) {
        Ok(ownership) => ownership,
        Err(lock_file) => {
            return failed(
                format!("child session is open elsewhere: {}", lock_file.display()),
                Some(database),
            );
        }
    };
    let session = Session::new(&database);
    if let Err(error) = session.set_parent(&assembly.parent_id, now).await {
        return failed(error.to_string(), Some(database));
    }
    let title: String = format!("{}: {}", request.agent, request.label)
        .chars()
        .take(TITLE_LIMIT)
        .collect();
    if let Err(error) = session.set_title(&title, now).await {
        return failed(error.to_string(), Some(database));
    }
    if let Err(error) = session.set_model(&entry.command, now).await {
        return failed(error.to_string(), Some(database));
    }
    let entry_tree = EntryTree::new(&database);
    let payload = match text_payload(&request.task) {
        Ok(payload) => payload,
        Err(error) => return failed(error.to_string(), Some(database)),
    };
    if let Err(error) = entry_tree
        .append(EntryKind::UserMessage, &payload, now)
        .await
    {
        return failed(error.to_string(), Some(database));
    }
    if interrupt.load(std::sync::atomic::Ordering::Relaxed) {
        return ChildRunOutput {
            state: TaskState::Interrupted,
            report: String::new(),
            usage: None,
            database: Some(database),
        };
    }
    let runs = ChildRuns::new(&assembly.parent_database);
    let native_session_id = runs
        .child(child_id)
        .await
        .ok()
        .flatten()
        .and_then(|record: ChildRunRecord| record.native_session_id);
    let (native_tx, mut native_rx) = tokio::sync::watch::channel(None);
    let mut turn = Box::pin(external::run_turn(external::ExternalTurnRequest {
        entry,
        workspace_root: assembly.workspace_root.clone(),
        task: request.task.clone(),
        native_session_id,
        child_id: child_id.clone(),
        call_entry: request.call_entry,
        gate: Arc::clone(&assembly.parent_gate),
        interrupt,
        native_id: native_tx,
    }));
    let mut native_open = true;
    let output = loop {
        tokio::select! {
            output = &mut turn => break output,
            changed = native_rx.changed(), if native_open => {
                match changed {
                    Ok(()) => {
                        let native = native_rx.borrow_and_update().clone();
                        if let Some(native) = native {
                            let _ = runs.set_native_session_id(child_id, &native).await;
                        }
                    }
                    Err(_) => native_open = false,
                }
            }
        }
    };
    if !output.report.is_empty()
        && let Ok(payload) = text_payload(&output.report)
    {
        let _ = entry_tree
            .append(EntryKind::AssistantMessage, &payload, now)
            .await;
    }
    ChildRunOutput {
        state: output.state,
        report: output.report,
        usage: None,
        database: Some(database),
    }
}

fn failed(reason: String, database: Option<crate::store::SessionDatabase>) -> ChildRunOutput {
    ChildRunOutput {
        state: TaskState::Failed,
        report: reason,
        usage: None,
        database,
    }
}