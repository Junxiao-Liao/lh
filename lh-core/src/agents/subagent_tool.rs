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
        ARG_AGENT_NONNULL, ARG_BACKGROUND_BOOL, ARG_CHILD_ID, ARG_MODEL_REFERENCE,
        ARG_TASK_REQUIRED, ARG_UNKNOWN_KEYS, BACKEND_REMOVED, INVALID_ARGUMENTS,
        LEGACY_EXTERNAL_CHILD_REMOVED, SUBAGENT_STARTED,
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

const ALLOWED_KEYS: [&str; 6] = [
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

fn parse_arguments(text: &str) -> Result<Arguments, String> {
    let value: Json = serde_json::from_str(text).map_err(|error| error.to_string())?;
    if value.get("backend").is_some_and(|value| !value.is_null()) {
        return Err(t!(BACKEND_REMOVED).to_string());
    }
    reject_unknown_keys(&value)?;
    let agent = match value.get("agent").filter(|value| !value.is_null()) {
        Some(value) => Some(
            value
                .as_str()
                .filter(|agent| !agent.is_empty())
                .ok_or_else(|| t!(ARG_AGENT_NONNULL).to_string())?
                .to_owned(),
        ),
        None => None,
    };
    let task = value["task"]
        .as_str()
        .filter(|task| !task.is_empty())
        .ok_or_else(|| t!(ARG_TASK_REQUIRED).to_string())?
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
                .ok_or_else(|| t!(ARG_MODEL_REFERENCE).to_string())?,
        ),
        None => None,
    };
    let background = match value.get("background").filter(|value| !value.is_null()) {
        Some(value) => value
            .as_bool()
            .ok_or_else(|| t!(ARG_BACKGROUND_BOOL).to_string())?,
        None => false,
    };
    let child_id = match value.get("child_id").filter(|value| !value.is_null()) {
        Some(value) => Some(
            value
                .as_str()
                .and_then(|id| SessionId::new(id).ok())
                .ok_or_else(|| t!(ARG_CHILD_ID).to_string())?,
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
            "required": ["task"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let arguments = match parse_arguments(&call.arguments) {
            Ok(arguments) => arguments,
            Err(detail) => {
                return self.rejected(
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
            output.push_str(&t!(
                super::strings::FULL_REPORT_LINE,
                path = file.path.as_str()
            ));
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
