use rust_i18n::t;
use std::sync::Arc;

use serde_json::Value as Json;

use crate::{
    agents::{ChildRunResult, ChildSpawnOutcome, ChildSpawnRequest},
    entry_tree::EntryOrdinal,
    prompts::{prompt_text, render_template},
    session_events::{DynamicWorkflowRunState, SessionEvent, TaskState},
    store::TimestampMs,
    tools::{DEFAULT_OUTPUT_LIMITS, bound_head},
};

use super::{
    child_prepare::SpawnPrepared,
    error::DynamicWorkflowsError,
    primitives::{RunState, SCHEMA_RETRIES},
    schema::{self, CompiledSchema},
    store::DynamicWorkflowChildRecord,
};

const JSON_RETRY_PROMPT: &str = include_str!("../../prompts/structured_output/json_retry.md");

pub(super) enum ChildOutcome {
    Report { report: String, value: Option<Json> },
    Failure { status: TaskState, report: String },
}

pub(super) async fn execute_child(
    state: Arc<RunState>,
    prepared: SpawnPrepared,
    call_entry: EntryOrdinal,
    now: TimestampMs,
) -> Result<ChildOutcome, DynamicWorkflowsError> {
    let spawned = tokio::select! {
        biased;
        _ = state.cancel.cancelled() => {
            return Err(DynamicWorkflowsError::Interrupted);
        }
        outcome = state.spawner.spawn(prepared.request.clone()) => outcome,
    };
    let (child_id, completion) = match spawned {
        Ok(ChildSpawnOutcome::Running {
            summary,
            completion,
        }) => (summary.child_id, completion),
        Ok(ChildSpawnOutcome::Completed(result)) => {
            return finish_child(&state, &prepared, result).await;
        }
        Err(error) => {
            return Ok(ChildOutcome::Failure {
                status: TaskState::Failed,
                report: error.to_string(),
            });
        }
    };
    if let Err(error) = state
        .store
        .record_child(&DynamicWorkflowChildRecord {
            run_id: state.run_id.clone(),
            start_order: prepared.start_order,
            prompt_digest: prepared.digest.clone(),
            child_session_id: child_id.clone(),
            agent: prepared.request.agent.clone(),
            label: prepared.label.clone(),
            report: None,
            created_at: now,
        })
        .await
    {
        state.spawner.interrupt_child(&child_id);
        return Err(error);
    }
    let mut summary = state.summary(DynamicWorkflowRunState::Running);
    summary.phase = prepared.phase.clone().or(summary.phase);
    state.events.emit(SessionEvent::DynamicWorkflowUpdated {
        dynamic_workflow: summary,
    });
    let Some(mut result) = wait_completion_or_cancel(&state, &child_id, completion).await? else {
        return Ok(ChildOutcome::Failure {
            status: TaskState::Unknown,
            report: t!(super::strings::CHILD_COMPLETION_LOST).to_string(),
        });
    };
    if let Some(schema) = &prepared.schema
        && result.status == TaskState::Completed
    {
        match CompiledSchema::compile(schema) {
            Err(error) => {
                result.status = TaskState::Failed;
                result.report = t!(
                    super::strings::SCHEMA_COMPILE_SUFFIX,
                    output = result.report.as_str(),
                    error = error.to_string()
                )
                .to_string();
            }
            Ok(compiled) => {
                let mut attempts = 0;
                while result.status == TaskState::Completed {
                    let parsed = schema::parse_object(&result.report)
                        .and_then(|value| compiled.validate(&value).map(|()| value));
                    match parsed {
                        Ok(value) => {
                            result.report = serde_json::to_string(&value).unwrap_or(result.report);
                            break;
                        }
                        Err(error) => {
                            attempts += 1;
                            if attempts > SCHEMA_RETRIES {
                                result.status = TaskState::Failed;
                                result.report = t!(
                                    super::strings::SCHEMA_VALIDATION_FAILED,
                                    output = result.report.as_str(),
                                    retries = SCHEMA_RETRIES.to_string(),
                                    error = error.to_string()
                                )
                                .to_string();
                                break;
                            }
                            let detail = error.to_string();
                            let repair = render_template(
                                prompt_text(JSON_RETRY_PROMPT),
                                &[("subject", "reply"), ("detail", &detail)],
                            );
                            let continuation = ChildSpawnRequest {
                                task: repair,
                                resuming: true,
                                child_id: Some(child_id.clone()),
                                new_child_id: None,
                                call_entry,
                                now,
                                ..prepared.request.clone()
                            };
                            let spawned = tokio::select! {
                                biased;
                                _ = state.cancel.cancelled() => {
                                    state.spawner.interrupt_child(&child_id);
                                    return Err(DynamicWorkflowsError::Interrupted);
                                }
                                outcome = state.spawner.spawn(continuation) => outcome,
                            };
                            match spawned {
                                Ok(ChildSpawnOutcome::Running { completion, .. }) => {
                                    match wait_completion_or_cancel(&state, &child_id, completion)
                                        .await?
                                    {
                                        Some(next) => result = next,
                                        None => break,
                                    }
                                }
                                Ok(ChildSpawnOutcome::Completed(next)) => result = next,
                                Err(error) => {
                                    result.status = TaskState::Failed;
                                    result.report = error.to_string();
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    finish_child(&state, &prepared, result).await
}

async fn wait_completion_or_cancel(
    state: &RunState,
    child_id: &crate::store::SessionId,
    completion: crate::agents::ChildCompletion,
) -> Result<Option<ChildRunResult>, DynamicWorkflowsError> {
    let wait = completion.wait();
    tokio::pin!(wait);
    tokio::select! {
        biased;
        _ = state.cancel.cancelled() => {
            state.spawner.interrupt_child(child_id);
            let _ = tokio::time::timeout(
                std::time::Duration::from_secs(2),
                &mut wait,
            )
            .await;
            Err(DynamicWorkflowsError::Interrupted)
        }
        result = &mut wait => Ok(result),
    }
}

async fn finish_child(
    state: &Arc<RunState>,
    prepared: &SpawnPrepared,
    result: ChildRunResult,
) -> Result<ChildOutcome, DynamicWorkflowsError> {
    let bounded = bound_head(&result.report, &DEFAULT_OUTPUT_LIMITS);
    let report = bounded.text.unwrap_or_default();
    if result.status == TaskState::Completed {
        state
            .store
            .set_child_report(&state.run_id, prepared.start_order, &report)
            .await?;
    }
    if let Some(usage) = result.usage {
        state.lock().spent_tokens += usage.total_input() + usage.output;
    }
    Ok(match result.status {
        TaskState::Completed => {
            let value = prepared
                .schema
                .as_ref()
                .and_then(|_| schema::parse_object(&report).ok());
            ChildOutcome::Report { report, value }
        }
        status => ChildOutcome::Failure { status, report },
    })
}
