//! The `workflow` tool: a model-authored script runs only after the gate
//! shows the script and its arguments; the run is recorded for audit and
//! resume. A `resume` argument replays a stored run without a new script
//! approval. User- and project-authored scripts launch through `/workflow`.

use std::sync::Arc;

use rust_i18n::t;
use serde_json::{Value as Json, json};

use crate::{
    agents::{BackendName, ChildSpawner},
    configuration::SharedConfiguration,
    provider::{CatalogStore, ProviderSet, ToolCall},
    session_events::WorkflowRunState,
    store::SessionDatabase,
    tools::{
        Action, DEFAULT_OUTPUT_LIMITS, Decision, EffectOutcome, ExecutionOutcome, ExecutionLocation,
        Termination, Tool, ToolCallContext, ToolResult, WorkflowScriptAction, bound_head,
    },
};

use super::{
    engine::{self, WorkflowRun},
    script::WorkflowOrigin,
    strings::INVALID_ARGUMENTS,
    trust,
};

pub struct WorkflowTool {
    spawner: Arc<dyn ChildSpawner>,
    configuration: SharedConfiguration,
    catalog: CatalogStore,
    providers: ProviderSet,
    database: SessionDatabase,
    events: Arc<dyn crate::session_events::EventSink>,
}

impl WorkflowTool {
    pub fn new(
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
    backend: Option<String>,
    budget_tokens: Option<u64>,
    resume: Option<String>,
}

fn parse_arguments(text: &str) -> Result<Arguments, String> {
    let value: Json = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let script = match value.get("script").filter(|value| !value.is_null()) {
        Some(value) => Some(
            value
                .as_str()
                .filter(|script| !script.is_empty())
                .ok_or_else(|| "script must be a non-empty string".to_owned())?
                .to_owned(),
        ),
        None => None,
    };
    let resume = match value.get("resume").filter(|value| !value.is_null()) {
        Some(value) => Some(
            value
                .as_str()
                .filter(|resume| !resume.is_empty())
                .ok_or_else(|| "resume must be a run id".to_owned())?
                .to_owned(),
        ),
        None => None,
    };
    if script.is_none() && resume.is_none() {
        return Err("either script or resume is required".to_owned());
    }
    let arguments = match value.get("arguments").filter(|value| !value.is_null()) {
        Some(value) if value.is_object() => value.clone(),
        Some(_) => return Err("arguments must be an object".to_owned()),
        None => Json::Null,
    };
    let backend = match value.get("backend").filter(|value| !value.is_null()) {
        Some(value) => Some(
            value
                .as_str()
                .and_then(BackendName::parse)
                .map(|name| name.as_str().to_owned())
                .ok_or_else(|| "backend must be \"lh\" or a valid external entry name".to_owned())?,
        ),
        None => None,
    };
    let budget_tokens = match value.get("budget_tokens").filter(|value| !value.is_null()) {
        Some(value) => Some(
            value
                .as_u64()
                .filter(|budget| *budget > 0)
                .ok_or_else(|| "budget_tokens must be a positive integer".to_owned())?,
        ),
        None => None,
    };
    Ok(Arguments {
        script,
        name: value["name"]
            .as_str()
            .filter(|name| !name.is_empty())
            .unwrap_or("model-workflow")
            .to_owned(),
        arguments,
        backend,
        budget_tokens,
        resume,
    })
}

#[async_trait::async_trait]
impl Tool for WorkflowTool {
    fn name(&self) -> &str {
        "workflow"
    }

    fn description(&self) -> &str {
        "Run a deterministic Lua workflow script that orchestrates child sessions. \
         Primitives: agent{prompt, agent, backend, label, phase, model, schema} returns \
         the child's report (or a schema-validated object, or a failure table); \
         parallel(thunks) runs thunks concurrently and waits for all; pipeline(items, \
         stages) advances each item through stages without a barrier; phase(name) groups \
         progress; log(line) is diagnostic only; budget() reads total/spent/remaining \
         tokens. Each child's backend resolves from agent().backend, then this tool's \
         optional backend override, then workflows.backend, then subagents.backend. \
         The script is a pure function of args and child reports: no clock, no randomness. \
         Every run shows the script and arguments for approval before any child starts; \
         children pass the same spawn approvals and tool policies as subagents. Use \
         resume with a run id to replay an interrupted run from its stored children."
    }

    fn input_schema(&self) -> Json {
        json!({
            "type": "object",
            "properties": {
                "script": {
                    "type": "string",
                    "description": "The Lua workflow script; required unless resuming."
                },
                "name": {
                    "type": "string",
                    "description": "A short run name for the progress view and approvals."
                },
                "arguments": {
                    "type": "object",
                    "description": "The args table the script receives."
                },
                "backend": {
                    "type": "string",
                    "description": "Optional run-level delegation backend override (\"lh\" or a configured external entry name); defaults to workflows.backend or subagents.backend."
                },
                "budget_tokens": {
                    "type": "integer",
                    "description": "Optional run-wide token budget the script reads through budget()."
                },
                "resume": {
                    "type": "string",
                    "description": "A stored run id to resume instead of running a new script."
                }
            },
            "additionalProperties": false
        })
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let arguments = match parse_arguments(&call.arguments) {
            Ok(arguments) => arguments,
            Err(detail) => {
                return self.base(
                    call,
                    ExecutionOutcome::Failed,
                    t!(INVALID_ARGUMENTS, detail = detail.as_str()).to_string(),
                );
            }
        };
        let run_id = match &arguments.resume {
            Some(resume) => match crate::session_events::WorkflowRunId::new(resume.clone()) {
                Ok(run_id) => Some(run_id),
                Err(error) => {
                    return self.base(call, ExecutionOutcome::Failed, error.to_string());
                }
            },
            None => None,
        };
        if run_id.is_none() {
            let script = arguments.script.clone().unwrap_or_default();
            let action = Action::WorkflowScript(WorkflowScriptAction {
                name: arguments.name.clone(),
                digest: trust::source_hash(&script),
                script,
                arguments: serde_json::to_string(&arguments.arguments).unwrap_or_default(),
            });
            match context
                .approval
                .authorize(&action, context.call_entry, context.now)
                .await
            {
                Decision::Allowed { .. } => {}
                Decision::Denied { reason } => {
                    return self.base(call, ExecutionOutcome::Rejected, reason);
                }
            }
        }
        let outcome = engine::run(WorkflowRun {
            run_id,
            name: arguments.name,
            origin: WorkflowOrigin::Model,
            script: arguments.script.unwrap_or_default(),
            arguments: arguments.arguments,
            backend: arguments.backend,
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
            now: context.now,
        })
        .await;
        match outcome {
            Ok(outcome) => {
                let text = outcome.result.unwrap_or_default();
                let bounded = bound_head(&text, &DEFAULT_OUTPUT_LIMITS);
                let mut result = self.base(
                    call,
                    match outcome.state {
                        WorkflowRunState::Completed => ExecutionOutcome::Completed,
                        WorkflowRunState::Interrupted => ExecutionOutcome::Failed,
                        _ => ExecutionOutcome::Failed,
                    },
                    format!(
                        "Workflow {} {}.\n{}",
                        outcome.run_id.as_str(),
                        outcome.state.as_str(),
                        bounded.text.unwrap_or_default()
                    ),
                );
                result.effect_outcome = EffectOutcome::Possible;
                if outcome.state == WorkflowRunState::Interrupted {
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

impl WorkflowTool {
    fn base(&self, call: &ToolCall, outcome: ExecutionOutcome, output: String) -> ToolResult {
        ToolResult {
            execution_location: ExecutionLocation::Host,
            call_id: call.call_id.clone(),
            tool_name: "workflow".to_owned(),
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

