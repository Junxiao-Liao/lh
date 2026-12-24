use std::sync::Arc;

use rust_i18n::t;
use serde_json::{Value as Json, json};

use crate::{
    agents::ChildSpawner,
    configuration::SharedConfiguration,
    provider::{CatalogStore, ProviderSet, ToolCall},
    session_events::DynamicWorkflowRunState,
    store::SessionDatabase,
    tools::{
        Action, DEFAULT_OUTPUT_LIMITS, Decision, DynamicWorkflowScriptAction, EffectOutcome,
        ExecutionLocation, ExecutionOutcome, Termination, Tool, ToolCallContext, ToolResult,
        bound_head,
    },
};

use super::{
    engine::{self, DynamicWorkflowRun},
    script::DynamicWorkflowOrigin,
    strings::{
        ARG_ARGUMENTS_OBJECT, ARG_BUDGET_TOKENS, ARG_RESUME_ID, ARG_SCRIPT_NONNULL,
        ARG_SCRIPT_OR_RESUME, ARG_UNKNOWN_KEYS, BACKEND_REMOVED, INVALID_ARGUMENTS,
    },
    trust,
};

pub(crate) struct DynamicWorkflowTool {
    spawner: Arc<dyn ChildSpawner>,
    configuration: SharedConfiguration,
    catalog: CatalogStore,
    providers: ProviderSet,
    database: SessionDatabase,
    events: Arc<dyn crate::session_events::EventSink>,
}

impl DynamicWorkflowTool {
    pub(crate) fn new(
        spawner: Arc<dyn ChildSpawner>,
        configuration: SharedConfiguration,
        catalog: CatalogStore,
        providers: ProviderSet,
        database: SessionDatabase,
        events: Arc<dyn crate::session_events::EventSink>,
    ) -> Self {
        Self {
            spawner,
            configuration,
            catalog,
            providers,
            database,
            events,
        }
    }
}

struct Arguments {
    script: Option<String>,
    name: String,
    arguments: Json,
    budget_tokens: Option<u64>,
    resume: Option<String>,
}

const ALLOWED_KEYS: [&str; 5] = ["arguments", "budget_tokens", "name", "resume", "script"];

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
    let script = match value.get("script").filter(|value| !value.is_null()) {
        Some(value) => Some(
            value
                .as_str()
                .filter(|script| !script.is_empty())
                .ok_or_else(|| t!(ARG_SCRIPT_NONNULL).to_string())?
                .to_owned(),
        ),
        None => None,
    };
    let resume = match value.get("resume").filter(|value| !value.is_null()) {
        Some(value) => Some(
            value
                .as_str()
                .filter(|resume| !resume.is_empty())
                .ok_or_else(|| t!(ARG_RESUME_ID).to_string())?
                .to_owned(),
        ),
        None => None,
    };
    if script.is_none() && resume.is_none() {
        return Err(t!(ARG_SCRIPT_OR_RESUME).to_string());
    }
    let arguments = match value.get("arguments").filter(|value| !value.is_null()) {
        Some(value) if value.is_object() => value.clone(),
        Some(_) => return Err(t!(ARG_ARGUMENTS_OBJECT).to_string()),
        None => Json::Null,
    };
    let budget_tokens = match value.get("budget_tokens").filter(|value| !value.is_null()) {
        Some(value) => Some(
            value
                .as_u64()
                .filter(|budget| *budget > 0)
                .ok_or_else(|| t!(ARG_BUDGET_TOKENS).to_string())?,
        ),
        None => None,
    };
    Ok(Arguments {
        script,
        name: value
            .get("name")
            .and_then(Json::as_str)
            .filter(|name| !name.is_empty())
            .unwrap_or("model-dynamic-workflow")
            .to_owned(),
        arguments,
        budget_tokens,
        resume,
    })
}

#[async_trait::async_trait]
impl Tool for DynamicWorkflowTool {
    fn name(&self) -> &str {
        "dynamic_workflow"
    }

    fn description(&self) -> &str {
        crate::prompts::dynamic_workflow_tool_definition().description()
    }

    fn input_schema(&self) -> Json {
        let definition = crate::prompts::dynamic_workflow_tool_definition();
        json!({
            "type": "object",
            "properties": {
                "script": {
                    "type": "string",
                    "minLength": 1,
                    "description": definition.param("script")
                },
                "name": {
                    "type": "string",
                    "description": definition.param("name")
                },
                "arguments": {
                    "type": "object",
                    "description": definition.param("arguments")
                },
                "budget_tokens": {
                    "type": "integer",
                    "description": definition.param("budget_tokens")
                },
                "resume": {
                    "type": "string",
                    "minLength": 1,
                    "description": definition.param("resume")
                }
            },
            "additionalProperties": false,
            "anyOf": [
                { "type": "object", "required": ["script"] },
                { "type": "object", "required": ["resume"] }
            ]
        })
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let arguments = match parse_arguments(&call.arguments) {
            Ok(arguments) => arguments,
            Err(detail) => {
                return self.base(
                    call,
                    ExecutionOutcome::Rejected,
                    t!(INVALID_ARGUMENTS, detail = detail.as_str()).to_string(),
                );
            }
        };
        let run_id = match &arguments.resume {
            Some(resume) => {
                match crate::session_events::DynamicWorkflowRunId::new(resume.clone()) {
                    Ok(run_id) => Some(run_id),
                    Err(error) => {
                        return self.base(call, ExecutionOutcome::Failed, error.to_string());
                    }
                }
            }
            None => None,
        };
        if run_id.is_none() {
            let script = arguments.script.clone().unwrap_or_default();
            let action = Action::DynamicWorkflowScript(DynamicWorkflowScriptAction {
                name: arguments.name.clone(),
                digest: trust::source_hash(&script),
                script,
                arguments: serde_json::to_string(&arguments.arguments).unwrap_or_default(),
            });
            let decision = tokio::select! {
                biased;
                _ = context.cancel.cancelled() => {
                    return crate::tools::interrupted_tool_result(call, ExecutionLocation::Host);
                }
                decision = context.approval.authorize(&action, context.call_entry, context.now, &context.cancel) => decision,
            };
            match decision {
                Decision::Allowed { .. } => {}
                Decision::Denied { reason } => {
                    return self.base(call, ExecutionOutcome::Rejected, reason);
                }
            }
        }
        let outcome = Box::pin(engine::run(DynamicWorkflowRun {
            run_id,
            name: arguments.name,
            origin: DynamicWorkflowOrigin::Model,
            script: arguments.script.unwrap_or_default(),
            arguments: arguments.arguments,
            budget_tokens: arguments.budget_tokens,
            approver: context.approval,
            call_entry: context.call_entry,
            spawner: Arc::clone(&self.spawner),
            configuration: self.configuration.clone(),
            catalog: self.catalog.clone(),
            providers: self.providers.clone(),
            database: self.database.clone(),
            events: Arc::clone(&self.events),
            interrupt: Arc::clone(&context.interrupt),
            cancel: context.cancel.child_token(),
            now: context.now,
        }))
        .await;
        match outcome {
            Ok(outcome) => {
                let text = outcome.result.unwrap_or_default();
                let bounded = bound_head(&text, &DEFAULT_OUTPUT_LIMITS);
                let mut result = self.base(
                    call,
                    match outcome.state {
                        DynamicWorkflowRunState::Completed => ExecutionOutcome::Completed,
                        DynamicWorkflowRunState::Interrupted => ExecutionOutcome::Failed,
                        _ => ExecutionOutcome::Failed,
                    },
                    format!(
                        "Dynamic workflow {} {}.\n{}",
                        outcome.run_id.as_str(),
                        outcome.state.as_str(),
                        bounded.text.unwrap_or_default()
                    ),
                );
                result.effect_outcome = EffectOutcome::Possible;
                if outcome.state == DynamicWorkflowRunState::Interrupted {
                    result.termination = Some(Termination::Interrupted);
                }
                result
            }
            Err(error) => {
                let mut result = self.base(call, ExecutionOutcome::Failed, error.to_string());
                result.effect_outcome = EffectOutcome::Possible;
                result
            }
        }
    }
}

impl DynamicWorkflowTool {
    fn base(&self, call: &ToolCall, outcome: ExecutionOutcome, output: String) -> ToolResult {
        ToolResult {
            execution_location: ExecutionLocation::Host,
            call_id: call.call_id.clone(),
            tool_name: "dynamic_workflow".to_owned(),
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
