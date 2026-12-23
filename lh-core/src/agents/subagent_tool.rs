use std::sync::Arc;

use rust_i18n::t;
use serde_json::{Value as Json, json};
use tokio_util::sync::CancellationToken;

use crate::{
    configuration::SharedConfiguration,
    prompts::{prompt_text, render_template},
    provider::{CatalogStore, ModelReference, ProviderSet, ToolCall},
    session_events::{ChildAccess, TaskState},
    store::SessionId,
    tools::{
        ChildReport, DEFAULT_OUTPUT_LIMITS, EffectOutcome, ExecutionOutcome, Termination, Tool,
        ToolCallContext, ToolResult, bound_head,
    },
};

use super::{
    BUILTIN_BACKEND, ChildCancelScope, ChildSpawnError, ChildSpawnOutcome, ChildSpawnRequest,
    ChildSpawner, SpawnApprover, resolve_agent,
    strings::{
        ARG_AGENT_NONNULL, ARG_BACKGROUND_BOOL, ARG_CHILD_ID, ARG_CHILD_ID_REQUIRED,
        ARG_MODEL_REFERENCE, ARG_SPAWN_WITH_CHILD_ID, ARG_TASK_REQUIRED,
        ARG_TASK_REQUIRED_COMPLETED_RESUME, ARG_UNKNOWN_ACTION, ARG_UNKNOWN_KEYS,
        BACKEND_REMOVED, INVALID_ARGUMENTS, LEGACY_EXTERNAL_CHILD_REMOVED, SUBAGENT_CANCELLED,
        SUBAGENT_NONE, SUBAGENT_STARTED,
    },
};

const RESUME_RECOVERY_PROMPT: &str = include_str!("../../prompts/agents/resume_recovery.md");

pub struct SubagentTool {
    spawner: Arc<dyn ChildSpawner>,
    configuration: SharedConfiguration,
    catalog: CatalogStore,
    providers: ProviderSet,
}

impl SubagentTool {
    pub fn new(
        spawner: Arc<dyn ChildSpawner>,
        configuration: SharedConfiguration,
        catalog: CatalogStore,
        providers: ProviderSet,
    ) -> Self {
        Self {
            spawner,
            configuration,
            catalog,
            providers,
        }
    }
}

enum Action {
    Spawn {
        agent: Option<String>,
        task: String,
        label: String,
        model: Option<ModelReference>,
        background: bool,
    },
    Resume {
        child_id: SessionId,
        agent: Option<String>,
        task: Option<String>,
        label: Option<String>,
        model: Option<ModelReference>,
        background: bool,
    },
    Cancel {
        child_id: SessionId,
    },
    Inspect {
        child_id: Option<SessionId>,
    },
}

const ALLOWED_KEYS: [&str; 7] = [
    "action",
    "agent",
    "background",
    "child_id",
    "description",
    "model",
    "task",
];

fn reject_unknown_keys(value: &Json) -> Result<(), String> {
    let Some(object) = value.as_object() else {
        return Ok(());
    };
    let mut unknown: Vec<String> = object
        .keys()
        .filter(|key| !ALLOWED_KEYS.contains(&key.as_str()))
        .cloned()
        .collect();
    if unknown.is_empty() {
        return Ok(());
    }
    unknown.sort();
    Err(t!(
        ARG_UNKNOWN_KEYS,
        keys = unknown.join(", ").as_str(),
        allowed = ALLOWED_KEYS.join(", ").as_str()
    )
    .to_string())
}

fn parse_optional_agent(value: &Json) -> Result<Option<String>, String> {
    match value.get("agent").filter(|value| !value.is_null()) {
        Some(value) => Ok(Some(
            value
                .as_str()
                .filter(|agent| !agent.is_empty())
                .ok_or_else(|| t!(ARG_AGENT_NONNULL).to_string())?
                .to_owned(),
        )),
        None => Ok(None),
    }
}

fn parse_optional_task(value: &Json) -> Result<Option<String>, String> {
    match value.get("task").filter(|value| !value.is_null()) {
        Some(value) => Ok(Some(
            value
                .as_str()
                .filter(|task| !task.is_empty())
                .ok_or_else(|| t!(ARG_TASK_REQUIRED).to_string())?
                .to_owned(),
        )),
        None => Ok(None),
    }
}

fn parse_optional_label(value: &Json) -> Option<String> {
    value
        .get("description")
        .and_then(Json::as_str)
        .filter(|description| !description.is_empty())
        .map(str::to_owned)
}

fn parse_optional_model(value: &Json) -> Result<Option<ModelReference>, String> {
    match value.get("model").filter(|value| !value.is_null()) {
        Some(value) => Ok(Some(
            value
                .as_str()
                .and_then(ModelReference::parse)
                .ok_or_else(|| t!(ARG_MODEL_REFERENCE).to_string())?,
        )),
        None => Ok(None),
    }
}

fn parse_background(value: &Json) -> Result<bool, String> {
    match value.get("background").filter(|value| !value.is_null()) {
        Some(value) => value
            .as_bool()
            .ok_or_else(|| t!(ARG_BACKGROUND_BOOL).to_string()),
        None => Ok(false),
    }
}

fn parse_optional_child_id(value: &Json) -> Result<Option<SessionId>, String> {
    match value.get("child_id").filter(|value| !value.is_null()) {
        Some(value) => Ok(Some(
            value
                .as_str()
                .and_then(|id| SessionId::new(id).ok())
                .ok_or_else(|| t!(ARG_CHILD_ID).to_string())?,
        )),
        None => Ok(None),
    }
}

fn parse_action(text: &str) -> Result<Action, String> {
    let value: Json = serde_json::from_str(text).map_err(|error| error.to_string())?;
    if value.get("backend").is_some_and(|value| !value.is_null()) {
        return Err(t!(BACKEND_REMOVED).to_string());
    }
    reject_unknown_keys(&value)?;
    let child_id = parse_optional_child_id(&value)?;
    let explicit_action = value
        .get("action")
        .filter(|value| !value.is_null())
        .map(|value| {
            value
                .as_str()
                .ok_or_else(|| t!(ARG_UNKNOWN_ACTION, action = value.to_string()).to_string())
        })
        .transpose()?;
    let action_name = match explicit_action {
        Some(name) => name,
        None if child_id.is_some() => "resume",
        None => "spawn",
    };
    match action_name {
        "spawn" => {
            if explicit_action.is_some() && child_id.is_some() {
                return Err(t!(ARG_SPAWN_WITH_CHILD_ID).to_string());
            }
            let agent = parse_optional_agent(&value)?;
            let task = parse_optional_task(&value)?
                .ok_or_else(|| t!(ARG_TASK_REQUIRED).to_string())?;
            let label = parse_optional_label(&value)
                .unwrap_or_else(|| task.chars().take(100).collect());
            let model = parse_optional_model(&value)?;
            let background = parse_background(&value)?;
            Ok(Action::Spawn {
                agent,
                task,
                label,
                model,
                background,
            })
        }
        "resume" => {
            let child_id =
                child_id.ok_or_else(|| t!(ARG_CHILD_ID_REQUIRED, action = "resume").to_string())?;
            let agent = parse_optional_agent(&value)?;
            let task = parse_optional_task(&value)?;
            let label = parse_optional_label(&value);
            let model = parse_optional_model(&value)?;
            let background = parse_background(&value)?;
            Ok(Action::Resume {
                child_id,
                agent,
                task,
                label,
                model,
                background,
            })
        }
        "cancel" => {
            let child_id =
                child_id.ok_or_else(|| t!(ARG_CHILD_ID_REQUIRED, action = "cancel").to_string())?;
            Ok(Action::Cancel { child_id })
        }
        "inspect" => Ok(Action::Inspect { child_id }),
        other => Err(t!(ARG_UNKNOWN_ACTION, action = other).to_string()),
    }
}

#[async_trait::async_trait]
impl Tool for SubagentTool {
    fn name(&self) -> &str {
        "subagent"
    }

    fn description(&self) -> &str {
        crate::prompts::subagent_tool_definition().description()
    }

    fn input_schema(&self) -> Json {
        let definition = crate::prompts::subagent_tool_definition();
        let configuration = self.configuration.get();
        let agents = super::catalog::catalog_entries(&configuration)
            .into_iter()
            .filter(|agent| agent.enabled)
            .collect::<Vec<_>>();
        let names = agents.iter().map(|agent| &agent.name).collect::<Vec<_>>();
        let choices = agents
            .iter()
            .map(|agent| format!("{}: {}", agent.name, agent.description))
            .collect::<Vec<_>>()
            .join(" ");
        json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["spawn", "resume", "cancel", "inspect"],
                    "description": definition.param("action")
                },
                "agent": {
                    "type": "string",
                    "enum": names,
                    "description": format!("{} {choices}", definition.param("agent"))
                },
                "task": {
                    "type": "string",
                    "description": definition.param("task")
                },
                "description": {
                    "type": "string",
                    "description": definition.param("description")
                },
                "model": {
                    "type": "string",
                    "description": definition.param("model")
                },
                "background": {
                    "type": "boolean",
                    "description": definition.param("background")
                },
                "child_id": {
                    "type": "string",
                    "description": definition.param("child_id")
                }
            },
            "additionalProperties": false
        })
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let action = match parse_action(&call.arguments) {
            Ok(action) => action,
            Err(detail) => {
                return self.rejected(
                    call,
                    t!(INVALID_ARGUMENTS, detail = detail.as_str()).to_string(),
                );
            }
        };
        match action {
            Action::Spawn {
                agent,
                task,
                label,
                model,
                background,
            } => {
                self.execute_spawn(
                    call,
                    context,
                    SpawnActionSpec {
                        requested_agent: agent,
                        task,
                        label,
                        requested_model: model,
                        background,
                    },
                )
                .await
            }
            Action::Resume {
                child_id,
                agent,
                task,
                label,
                model,
                background,
            } => {
                self.execute_resume(
                    call,
                    context,
                    ResumeActionSpec {
                        child_id,
                        requested_agent: agent,
                        requested_task: task,
                        requested_label: label,
                        requested_model: model,
                        background,
                    },
                )
                .await
            }
            Action::Cancel { child_id } => self.execute_cancel(call, context, child_id).await,
            Action::Inspect { child_id } => self.execute_inspect(call, child_id).await,
        }
    }
}

struct SpawnActionSpec {
    requested_agent: Option<String>,
    task: String,
    label: String,
    requested_model: Option<ModelReference>,
    background: bool,
}

struct ResumeActionSpec {
    child_id: SessionId,
    requested_agent: Option<String>,
    requested_task: Option<String>,
    requested_label: Option<String>,
    requested_model: Option<ModelReference>,
    background: bool,
}

impl SubagentTool {
    async fn execute_spawn(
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
                &configuration,
                agent,
                requested_model.as_ref(),
                &label,
                &self.providers,
                &self.catalog,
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

    async fn execute_resume(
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
        let Some(record) = self.spawner.child_record(&child_id).await else {
            return self.rejected(
                call,
                ChildSpawnError::NotAChild { child_id }.to_string(),
            );
        };
        if record.backend != BUILTIN_BACKEND {
            return self.rejected(
                call,
                t!(
                    LEGACY_EXTERNAL_CHILD_REMOVED,
                    child_id = record.child_id.as_str()
                )
                .to_string(),
            );
        }
        if let Some(requested) = requested_agent.as_deref()
            && requested != record.agent
        {
            return self.rejected(
                call,
                ChildSpawnError::AgentMismatch {
                    child_id,
                    requested: requested.to_owned(),
                    actual: record.agent,
                }
                .to_string(),
            );
        }
        if record.state.is_active() {
            return self.rejected(call, ChildSpawnError::Running { child_id }.to_string());
        }
        if !record.resumable
            && !matches!(
                record.state,
                TaskState::Completed | TaskState::Failed | TaskState::Interrupted
            )
        {
            return self.rejected(
                call,
                ChildSpawnError::NotResumable {
                    child_id,
                    state: record.state,
                }
                .to_string(),
            );
        }
        let task = match requested_task {
            Some(task) => task,
            None if matches!(record.state, TaskState::Failed | TaskState::Interrupted) => {
                let reason = record
                    .failure_reason
                    .as_deref()
                    .unwrap_or_else(|| record.state.as_str());
                render_template(prompt_text(RESUME_RECOVERY_PROMPT), &[("reason", reason)])
            }
            None => {
                return self.rejected(call, t!(ARG_TASK_REQUIRED_COMPLETED_RESUME).to_string());
            }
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
                &configuration,
                agent,
                selected_model,
                &label,
                &self.providers,
                &self.catalog,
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

    async fn execute_cancel(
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

    async fn execute_inspect(&self, call: &ToolCall, child_id: Option<SessionId>) -> ToolResult {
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
        result: super::ChildRunResult,
    ) -> ToolResult {
        let mut output = result.report.clone();
        if let Some(file) = &result.output_file {
            output.push_str(&t!(
                super::strings::FULL_REPORT_LINE,
                path = file.path.as_str()
            ));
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

    fn rejected(&self, call: &ToolCall, reason: String) -> ToolResult {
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
