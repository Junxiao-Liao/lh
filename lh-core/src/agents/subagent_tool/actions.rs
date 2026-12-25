use rust_i18n::t;
use serde_json::{Value as Json, json};
use tokio_util::sync::CancellationToken;

use crate::{
    agents::{
        BUILTIN_BACKEND, ChildCancelScope, ChildRunResult, ChildSpawnError, ChildSpawnOutcome,
        ChildSpawnRequest, SpawnApprovalRequest, SpawnApprover, resolve_agent, resume_hint,
        strings::{
            ARG_TASK_REQUIRED_COMPLETED_RESUME, FULL_REPORT_LINE, LEGACY_EXTERNAL_CHILD_REMOVED,
            SUBAGENT_CANCELLED, SUBAGENT_NONE, SUBAGENT_STARTED,
        },
    },
    project_state::project_state_paths,
    prompts::{prompt_text, render_template},
    provider::{ModelReference, ToolCall},
    session_events::{ChildAccess, TaskState},
    store::SessionId,
    tools::{
        ChildReport, DEFAULT_OUTPUT_LIMITS, EffectOutcome, ExecutionOutcome, Termination,
        ToolCallContext, ToolResult, bound_head,
    },
};

use super::SubagentTool;

const RESUME_RECOVERY_PROMPT: &str = include_str!("../../../prompts/agents/resume_recovery.md");

pub(super) struct SpawnActionSpec {
    pub(super) requested_agent: Option<String>,
    pub(super) task: String,
    pub(super) label: String,
    pub(super) requested_model: Option<ModelReference>,
    pub(super) background: bool,
}

pub(super) struct ResumeActionSpec {
    pub(super) child_id: SessionId,
    pub(super) requested_agent: Option<String>,
    pub(super) requested_task: Option<String>,
    pub(super) requested_label: Option<String>,
    pub(super) requested_model: Option<ModelReference>,
    pub(super) background: bool,
}

impl SubagentTool {
    pub(super) async fn execute_spawn(
        &self,
        call: &ToolCall,
        context: &ToolCallContext<'_>,
        spec: SpawnActionSpec,
    ) -> ToolResult {
        let SpawnActionSpec {
            requested_agent,
            task,
            label,
            requested_model,
            background,
        } = spec;
        let configuration = self.configuration.get();
        let agent = match resolve_agent(requested_agent.as_deref(), None) {
            Ok(agent) => agent,
            Err(reason) => return self.rejected(call, reason),
        };
        let approver = SpawnApprover {
            approver: context.approval,
            cancel: context.cancel.clone(),
            call_entry: context.call_entry,
            now: context.now,
        };
        let model = match approver
            .authorize(
                &SpawnApprovalRequest {
                    configuration: &configuration,
                    agent,
                    task_label: &label,
                    providers: &self.providers,
                    catalog: &self.catalog,
                },
                requested_model.as_ref(),
            )
            .await
        {
            Ok(model) => model,
            Err(failure) => return self.rejected(call, failure.to_string()),
        };
        let (cancel_scope, cancel) = if background {
            (ChildCancelScope::SessionLifetime, CancellationToken::new())
        } else {
            (ChildCancelScope::CallerTurn, context.cancel.clone())
        };
        let request = ChildSpawnRequest {
            agent: agent.name.to_owned(),
            task,
            label,
            model: model.clone(),
            effort: None,
            background,
            notify_parent: true,
            cancel_scope,
            resuming: false,
            child_id: None,
            new_child_id: None,
            cancel,
            call_entry: context.call_entry,
            now: context.now,
        };
        self.dispatch_spawn(call, agent.access, model.as_str(), request)
            .await
    }

    pub(super) async fn execute_resume(
        &self,
        call: &ToolCall,
        context: &ToolCallContext<'_>,
        spec: ResumeActionSpec,
    ) -> ToolResult {
        let ResumeActionSpec {
            child_id,
            requested_agent,
            requested_task,
            requested_label,
            requested_model,
            background,
        } = spec;
        let record = match self
            .validate_resumable_child(&child_id, requested_agent.as_deref())
            .await
        {
            Ok(record) => record,
            Err(message) => return self.rejected(call, message),
        };
        let task = match resolve_resume_task(&record, requested_task) {
            Ok(task) => task,
            Err(message) => return self.rejected(call, message),
        };
        let configuration = self.configuration.get();
        let agent = match resolve_agent(Some(record.agent.as_str()), None) {
            Ok(agent) => agent,
            Err(reason) => return self.rejected(call, reason),
        };
        let label = requested_label.unwrap_or_else(|| record.label.clone());
        let existing_model = ModelReference::parse(&record.model);
        let selected_model = requested_model.as_ref().or(existing_model.as_ref());
        let approver = SpawnApprover {
            approver: context.approval,
            cancel: context.cancel.clone(),
            call_entry: context.call_entry,
            now: context.now,
        };
        let model = match approver
            .authorize(
                &SpawnApprovalRequest {
                    configuration: &configuration,
                    agent,
                    task_label: &label,
                    providers: &self.providers,
                    catalog: &self.catalog,
                },
                selected_model,
            )
            .await
        {
            Ok(model) => model,
            Err(failure) => return self.rejected(call, failure.to_string()),
        };
        let (cancel_scope, cancel) = if background {
            (ChildCancelScope::SessionLifetime, CancellationToken::new())
        } else {
            (ChildCancelScope::CallerTurn, context.cancel.clone())
        };
        let request = ChildSpawnRequest {
            agent: agent.name.to_owned(),
            task,
            label,
            model: model.clone(),
            effort: None,
            background,
            notify_parent: true,
            cancel_scope,
            resuming: true,
            child_id: Some(child_id),
            new_child_id: None,
            cancel,
            call_entry: context.call_entry,
            now: context.now,
        };
        self.dispatch_spawn(call, agent.access, model.as_str(), request)
            .await
    }

    async fn validate_resumable_child(
        &self,
        child_id: &SessionId,
        requested_agent: Option<&str>,
    ) -> Result<crate::agents::ChildRunRecord, String> {
        let Some(record) = self.spawner.child_record(child_id).await else {
            return Err(ChildSpawnError::NotAChild {
                child_id: child_id.clone(),
            }
            .to_string());
        };
        if record.backend != BUILTIN_BACKEND {
            return Err(t!(
                LEGACY_EXTERNAL_CHILD_REMOVED,
                child_id = record.child_id.as_str()
            )
            .to_string());
        }
        if let Some(requested) = requested_agent
            && requested != record.agent
        {
            return Err(ChildSpawnError::AgentMismatch {
                child_id: child_id.clone(),
                requested: requested.to_owned(),
                actual: record.agent,
            }
            .to_string());
        }
        if record.state.is_active() {
            return Err(ChildSpawnError::Running {
                child_id: child_id.clone(),
            }
            .to_string());
        }
        if !record.resumable
            && !matches!(
                record.state,
                TaskState::Completed | TaskState::Failed | TaskState::Interrupted
            )
        {
            return Err(ChildSpawnError::NotResumable {
                child_id: child_id.clone(),
                state: record.state,
            }
            .to_string());
        }
        Ok(record)
    }
}

fn resolve_resume_task(
    record: &crate::agents::ChildRunRecord,
    requested_task: Option<String>,
) -> Result<String, String> {
    match requested_task {
        Some(task) => Ok(task),
        None if matches!(record.state, TaskState::Failed | TaskState::Interrupted) => {
            let reason = record
                .failure_reason
                .as_deref()
                .unwrap_or_else(|| record.state.as_str());
            Ok(render_template(
                prompt_text(RESUME_RECOVERY_PROMPT),
                &[("reason", reason)],
            ))
        }
        None => Err(t!(ARG_TASK_REQUIRED_COMPLETED_RESUME).to_string()),
    }
}

impl SubagentTool {
    pub(super) async fn execute_cancel(
        &self,
        call: &ToolCall,
        context: &ToolCallContext<'_>,
        child_id: SessionId,
    ) -> ToolResult {
        match self.spawner.cancel_child(&child_id, context.now).await {
            Ok(record) => {
                let text = t!(
                    SUBAGENT_CANCELLED,
                    child_id = record.child_id.as_str(),
                    state = record.state.as_str(),
                    resumable = record.resumable.to_string().as_str()
                )
                .to_string();
                let mut result = self.base(call, ExecutionOutcome::Completed, text);
                result.effect_outcome = EffectOutcome::Possible;
                result
            }
            Err(error) => self.rejected(call, error.to_string()),
        }
    }

    pub(super) async fn execute_inspect(
        &self,
        call: &ToolCall,
        child_id: Option<SessionId>,
    ) -> ToolResult {
        match child_id {
            None => {
                let children = self.spawner.all_children().await;
                if children.is_empty() {
                    return self.base(
                        call,
                        ExecutionOutcome::Completed,
                        t!(SUBAGENT_NONE).to_string(),
                    );
                }
                let entries: Vec<Json> = children
                    .into_iter()
                    .map(|record| {
                        json!({
                            "child_id": record.child_id.as_str(),
                            "agent": record.agent,
                            "label": record.label,
                            "disposition": record.disposition.as_str(),
                            "state": record.state.as_str(),
                            "attempt": record.attempt,
                            "model": record.model,
                            "started_at_ms": record.started_at.map(|ts| ts.0),
                            "ended_at_ms": record.ended_at.map(|ts| ts.0),
                            "resumable": record.resumable,
                            "failure_reason": record.failure_reason,
                        })
                    })
                    .collect();
                let rendered = serde_json::to_string_pretty(&entries).unwrap_or_default();
                let bounded = bound_head(&rendered, &DEFAULT_OUTPUT_LIMITS);
                self.base(
                    call,
                    ExecutionOutcome::Completed,
                    bounded.text.unwrap_or_default(),
                )
            }
            Some(child_id) => match self.spawner.inspect_child(&child_id).await {
                Ok(inspection) => {
                    let rendered = serde_json::to_string_pretty(&inspection).unwrap_or_default();
                    let bounded = bound_head(&rendered, &DEFAULT_OUTPUT_LIMITS);
                    self.base(
                        call,
                        ExecutionOutcome::Completed,
                        bounded.text.unwrap_or_default(),
                    )
                }
                Err(error) => self.rejected(call, error.to_string()),
            },
        }
    }

    async fn dispatch_spawn(
        &self,
        call: &ToolCall,
        access: ChildAccess,
        model_display: &str,
        request: ChildSpawnRequest,
    ) -> ToolResult {
        match self.spawner.spawn(request).await {
            Ok(ChildSpawnOutcome::Completed(result)) => {
                self.completed(call, access, model_display, result)
            }
            Ok(ChildSpawnOutcome::Running { summary, .. }) => {
                let notice = t!(
                    SUBAGENT_STARTED,
                    agent = summary.agent.as_str(),
                    disposition = summary.disposition.as_str(),
                    child_id = summary.child_id.as_str()
                )
                .to_string();
                let mut result = self.base(call, ExecutionOutcome::Running, notice);
                result.effect_outcome = EffectOutcome::Possible;
                result.child = Some(ChildReport {
                    child_id: summary.child_id,
                    agent: summary.agent,
                    access,
                    model: model_display.to_owned(),
                    status: summary.state,
                    usage: None,
                });
                result
            }
            Err(error) => {
                let outcome = match &error {
                    ChildSpawnError::Running { .. }
                    | ChildSpawnError::NotAChild { .. }
                    | ChildSpawnError::AgentMismatch { .. }
                    | ChildSpawnError::LegacyBackend { .. }
                    | ChildSpawnError::NotResumable { .. } => ExecutionOutcome::Rejected,
                    ChildSpawnError::Failed { .. } => ExecutionOutcome::Failed,
                };
                let mut result = self.base(call, outcome, error.to_string());
                result.effect_outcome = EffectOutcome::None;
                result
            }
        }
    }

    fn completed(
        &self,
        call: &ToolCall,
        access: ChildAccess,
        model: &str,
        result: ChildRunResult,
    ) -> ToolResult {
        let mut output = result.report.clone();
        if let Some(file) = &result.output_file {
            let readable = file
                .clone()
                .resolved_in(&project_state_paths(&self.workspace_root));
            output.push_str(&t!(FULL_REPORT_LINE, path = readable.path.as_str()));
        }
        if result.status != TaskState::Completed && result.summary.resumable {
            if !output.is_empty() {
                output.push('\n');
            }
            output.push_str(&resume_hint(result.summary.child_id.as_str()));
        }
        let outcome = match result.status {
            TaskState::Completed => ExecutionOutcome::Completed,
            TaskState::Interrupted => ExecutionOutcome::Failed,
            _ => ExecutionOutcome::Failed,
        };
        let mut tool_result = self.base(call, outcome, output);
        tool_result.effect_outcome = EffectOutcome::Possible;
        tool_result.output_file = result.output_file;
        if result.status == TaskState::Interrupted {
            tool_result.termination = Some(Termination::Interrupted);
        }
        tool_result.child = Some(ChildReport {
            child_id: result.summary.child_id,
            agent: result.summary.agent,
            access,
            model: model.to_owned(),
            status: result.status,
            usage: result.usage,
        });
        tool_result
    }

    pub(super) fn rejected(&self, call: &ToolCall, reason: String) -> ToolResult {
        let mut result = self.base(call, ExecutionOutcome::Rejected, reason);
        result.effect_outcome = EffectOutcome::None;
        result
    }

    fn base(&self, call: &ToolCall, outcome: ExecutionOutcome, output: String) -> ToolResult {
        ToolResult {
            execution_location: crate::tools::ExecutionLocation::Host,
            call_id: call.call_id.clone(),
            tool_name: "subagent".to_owned(),
            operation: call.arguments.clone(),
            execution_outcome: outcome,
            effect_outcome: EffectOutcome::None,
            termination: None,
            exit_code: None,
            bounded_output: Some(output),
            omission: None,
            output_file: None,
            output_unavailable: false,
            served: None,
            files: None,
            edit_mode: None,
            image: None,
            task: None,
            child: None,
        }
    }
}
