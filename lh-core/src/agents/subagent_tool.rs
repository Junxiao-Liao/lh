use std::sync::Arc;

use rust_i18n::t;
use serde_json::{Value as Json, json};

use crate::{
    configuration::SharedConfiguration,
    provider::{CatalogStore, ModelReference, ProviderSet, ToolCall},
    session_events::ChildAccess,
    store::SessionId,
    tools::{
        ChildReport, EffectOutcome, ExecutionOutcome, Termination, Tool, ToolCallContext,
        ToolResult,
    },
};

use super::{
    BUILTIN_BACKEND, ChildSpawnRequest, ChildSpawner, SpawnApprover, resolve_agent,
    strings::{
        BACKEND_REMOVED, INVALID_ARGUMENTS, LEGACY_EXTERNAL_CHILD_REMOVED, SUBAGENT_STARTED,
    },
};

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

struct Arguments {
    agent: Option<String>,
    task: String,
    label: String,
    model: Option<ModelReference>,
    background: bool,
    child_id: Option<SessionId>,
}

fn parse_arguments(text: &str) -> Result<Arguments, String> {
    let value: Json = serde_json::from_str(text).map_err(|error| error.to_string())?;
    if value.get("backend").is_some_and(|value| !value.is_null()) {
        return Err(t!(BACKEND_REMOVED).to_string());
    }
    let agent = match value.get("agent").filter(|value| !value.is_null()) {
        Some(value) => Some(
            value
                .as_str()
                .filter(|agent| !agent.is_empty())
                .ok_or_else(|| "agent must be a non-empty string".to_owned())?
                .to_owned(),
        ),
        None => None,
    };
    let task = value["task"]
        .as_str()
        .filter(|task| !task.is_empty())
        .ok_or_else(|| "task is required".to_owned())?
        .to_owned();
    let label = value["description"]
        .as_str()
        .filter(|description| !description.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| task.chars().take(100).collect());
    let model = match value.get("model").filter(|value| !value.is_null()) {
        Some(value) => Some(
            value
                .as_str()
                .and_then(ModelReference::parse)
                .ok_or_else(|| "model must be a provider/model reference".to_owned())?,
        ),
        None => None,
    };
    let background = match value.get("background").filter(|value| !value.is_null()) {
        Some(value) => value
            .as_bool()
            .ok_or_else(|| "background must be a boolean".to_owned())?,
        None => false,
    };
    let child_id = match value.get("child_id").filter(|value| !value.is_null()) {
        Some(value) => Some(
            value
                .as_str()
                .and_then(|id| SessionId::new(id).ok())
                .ok_or_else(|| "child_id must be a session id".to_owned())?,
        ),
        None => None,
    };
    Ok(Arguments {
        agent,
        task,
        label,
        model,
        background,
        child_id,
    })
}

#[async_trait::async_trait]
impl Tool for SubagentTool {
    fn name(&self) -> &str {
        "subagent"
    }

    fn description(&self) -> &str {
        "Delegate one task to a native lh subagent in an isolated child session. \
         Choose agent explore for read-only investigation or general for delegated \
         implementation (enabled by default; can be disabled in /config). Brief the \
         child like a colleague that sees none of this conversation: goal, relevant \
         paths, what was tried, constraints, expected output. background runs \
         concurrently and reports by notification; foreground blocks until the \
         report arrives. Foreground calls in one message run in order; a brief that \
         depends on a report waits for a later turn. Continue an idle native child \
         of this session with child_id; a running child rejects a second task. The \
         child's bounded final report returns here; never invent its findings."
    }

    fn input_schema(&self) -> Json {
        json!({
            "type": "object",
            "properties": {
                "agent": {
                    "type": "string",
                    "description": "The native lh agent to run: explore or general. Required for a new child; optional when continuing child_id."
                },
                "task": {
                    "type": "string",
                    "description": "The full brief for the child; it sees none of this conversation."
                },
                "description": {
                    "type": "string",
                    "description": "A short label for the run, shown in the footer and approvals."
                },
                "model": {
                    "type": "string",
                    "description": "Optional provider/model override; a model other than the configured one needs approval."
                },
                "background": {
                    "type": "boolean",
                    "description": "Run concurrently and report by notification instead of blocking this call."
                },
                "child_id": {
                    "type": "string",
                    "description": "Continue an idle child of this session by its session id."
                }
            },
            "required": ["task"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let arguments = match parse_arguments(&call.arguments) {
            Ok(arguments) => arguments,
            Err(detail) => {
                return self.failed(
                    call,
                    t!(INVALID_ARGUMENTS, detail = detail.as_str()).to_string(),
                );
            }
        };
        let configuration = self.configuration.get();
        let existing = match &arguments.child_id {
            Some(child_id) => self.spawner.child_record(child_id).await,
            None => None,
        };
        if let Some(record) = &existing
            && record.backend != BUILTIN_BACKEND
        {
            return self.rejected(
                call,
                t!(
                    LEGACY_EXTERNAL_CHILD_REMOVED,
                    child_id = record.child_id.as_str()
                )
                .to_string(),
            );
        }
        let requested_agent = match &arguments.agent {
            Some(agent) => Some(agent.as_str()),
            None => existing.as_ref().map(|record| record.agent.as_str()),
        };
        let agent = match resolve_agent(requested_agent, None) {
            Ok(agent) => agent,
            Err(reason) => return self.failed(call, reason),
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
                arguments.model.as_ref(),
                &arguments.label,
                &self.providers,
                &self.catalog,
            )
            .await
        {
            Ok(model) => model,
            Err(failure) => return self.rejected(call, failure.to_string()),
        };
        let access = agent.access;
        let model_display = model.as_str().to_owned();
        let request = ChildSpawnRequest {
            agent: agent.name.to_owned(),
            task: arguments.task,
            label: arguments.label,
            model,
            effort: None,
            background: arguments.background,
            notify_parent: true,
            child_id: arguments.child_id,
            new_child_id: None,
            cancel: context.cancel.clone(),
            call_entry: context.call_entry,
            now: context.now,
        };
        match self.spawner.spawn(request).await {
            Ok(super::ChildSpawnOutcome::Completed(result)) => {
                self.completed(call, access, &model_display, result)
            }
            Ok(super::ChildSpawnOutcome::Running { summary, .. }) => {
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
                    model: model_display,
                    status: summary.state,
                    usage: None,
                });
                result
            }
            Err(error) => {
                let outcome = match &error {
                    super::ChildSpawnError::Running { .. } => ExecutionOutcome::Rejected,
                    _ => ExecutionOutcome::Failed,
                };
                let mut result = self.base(call, outcome, error.to_string());
                result.effect_outcome = EffectOutcome::None;
                result
            }
        }
    }
}

impl SubagentTool {
    fn completed(
        &self,
        call: &ToolCall,
        access: ChildAccess,
        model: &str,
        result: super::ChildRunResult,
    ) -> ToolResult {
        let mut output = result.report.clone();
        if let Some(file) = &result.output_file {
            output.push_str(&format!("\nFull report: {}", file.path));
        }
        let outcome = match result.status {
            crate::session_events::TaskState::Completed => ExecutionOutcome::Completed,
            crate::session_events::TaskState::Interrupted => ExecutionOutcome::Failed,
            _ => ExecutionOutcome::Failed,
        };
        let mut tool_result = self.base(call, outcome, output);
        tool_result.effect_outcome = EffectOutcome::Possible;
        tool_result.output_file = result.output_file;
        if result.status == crate::session_events::TaskState::Interrupted {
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

    fn failed(&self, call: &ToolCall, reason: String) -> ToolResult {
        let mut result = self.base(call, ExecutionOutcome::Failed, reason);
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
