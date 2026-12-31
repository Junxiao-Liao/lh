mod saved_scripts;
mod tool_arguments;

use std::{path::PathBuf, sync::Arc};

use rust_i18n::t;
use serde_json::{Value as Json, json};

use crate::{
    agents::ChildSpawner,
    configuration::SharedConfiguration,
    provider::{ProviderSet, ToolCall},
    session_events::{DynamicWorkflowRunId, DynamicWorkflowRunState},
    store::SessionDatabase,
    tools::{
        Action, Decision, DynamicWorkflowScriptAction, EffectOutcome, ExecutionLocation,
        ExecutionOutcome, ExternalOutput, Termination, Tool, ToolCallContext, ToolResult,
    },
};

use super::{
    active_runs::ActiveDynamicWorkflows,
    engine::{self, DynamicWorkflowOutcome, DynamicWorkflowRun},
    script::DynamicWorkflowOrigin,
    strings::{INVALID_ARGUMENTS, STOPPED_BY_USER},
    trust,
};

use tool_arguments::{Request, RequestedScript, RunRequest, parse_arguments};

pub(crate) use saved_scripts::SavedScripts;

pub(crate) struct DynamicWorkflowTool {
    pub(crate) spawner: Arc<dyn ChildSpawner>,
    pub(crate) configuration: SharedConfiguration,
    pub(crate) providers: ProviderSet,
    pub(crate) database: SessionDatabase,
    pub(crate) events: Arc<dyn crate::session_events::EventSink>,
    pub(crate) active: Arc<ActiveDynamicWorkflows>,
    pub(crate) workspace_root: PathBuf,
    pub(crate) saved_scripts: SavedScripts,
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
                "saved": {
                    "type": "string",
                    "minLength": 1,
                    "description": definition.param("saved")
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
            "additionalProperties": false
        })
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let request = match parse_arguments(&call.arguments) {
            Ok(Request::Run(request)) => request,
            Ok(Request::ListSaved) => {
                return ToolResult::completed(call, self.saved_scripts.listing().await);
            }
            Err(detail) => {
                let reason = t!(INVALID_ARGUMENTS, detail = detail.as_str());
                return ToolResult::rejected(call, reason.to_string());
            }
        };
        let RunRequest {
            script,
            arguments,
            budget_tokens,
        } = request;
        let start = tokio::select! {
            biased;
            _ = context.cancel.cancelled() => {
                return crate::tools::interrupted_tool_result(call, ExecutionLocation::Host);
            }
            start = self.allowed_start(script, &arguments, context) => match start {
                Ok(start) => start,
                Err(reason) => return ToolResult::rejected(call, reason),
            },
        };
        let outcome = Box::pin(engine::run(DynamicWorkflowRun {
            run_id: start.run_id,
            name: start.name,
            origin: start.origin,
            script: start.script,
            arguments,
            budget_tokens,
            approver: context.approval,
            call_entry: context.call_entry,
            spawner: Arc::clone(&self.spawner),
            configuration: self.configuration.clone(),
            providers: self.providers.clone(),
            database: self.database.clone(),
            events: Arc::clone(&self.events),
            active: Arc::clone(&self.active),
            cancel: context.cancel.clone(),
            now: context.now,
        }))
        .await;
        match outcome {
            Ok(outcome) => self.run_result(call, outcome, context).await,
            Err(error) => {
                let mut result = self.base(call, ExecutionOutcome::Failed, error.to_string());
                result.effect_outcome = EffectOutcome::Possible;
                result
            }
        }
    }
}

struct AllowedStart {
    run_id: Option<DynamicWorkflowRunId>,
    name: String,
    origin: DynamicWorkflowOrigin,
    script: String,
}

impl DynamicWorkflowTool {
    async fn allowed_start(
        &self,
        requested: RequestedScript,
        arguments: &Json,
        context: &ToolCallContext<'_>,
    ) -> Result<AllowedStart, String> {
        let start = match requested {
            RequestedScript::Resumed(run_id) => {
                return Ok(AllowedStart {
                    run_id: Some(run_id),
                    name: String::new(),
                    origin: DynamicWorkflowOrigin::Model,
                    script: String::new(),
                });
            }
            RequestedScript::Written { name, script } => AllowedStart {
                run_id: None,
                name,
                origin: DynamicWorkflowOrigin::Model,
                script,
            },
            RequestedScript::Saved(name) => {
                let saved = self
                    .saved_scripts
                    .trusted_script(&name, arguments, context.now)
                    .await?;
                AllowedStart {
                    run_id: None,
                    name: saved.name,
                    origin: saved.origin,
                    script: saved.source,
                }
            }
        };
        let action = Action::DynamicWorkflowScript(DynamicWorkflowScriptAction {
            name: start.name.clone(),
            digest: trust::source_hash(&start.script),
            script: start.script.clone(),
            arguments: arguments.to_string(),
        });
        match context
            .approval
            .authorize(&action, context.call_entry, context.now, &context.cancel)
            .await
        {
            Decision::Allowed { .. } => Ok(start),
            Decision::Denied { reason } => Err(reason),
        }
    }

    async fn run_result(
        &self,
        call: &ToolCall,
        outcome: DynamicWorkflowOutcome,
        context: &ToolCallContext<'_>,
    ) -> ToolResult {
        let execution = match outcome.state {
            DynamicWorkflowRunState::Completed => ExecutionOutcome::Completed,
            _ => ExecutionOutcome::Failed,
        };
        let mut result = self.base(call, execution, String::new());
        result.effect_outcome = EffectOutcome::Possible;
        let interrupted = outcome.state == DynamicWorkflowRunState::Interrupted;
        let state = if interrupted && !context.cancel.is_cancelled() {
            t!(STOPPED_BY_USER).to_string()
        } else {
            outcome.state.as_str().to_owned()
        };
        if interrupted && context.cancel.is_cancelled() {
            result.termination = Some(Termination::Interrupted);
        }
        ExternalOutput {
            text: format!(
                "Dynamic workflow {} {state}.\n{}",
                outcome.run_id.as_str(),
                outcome.result.unwrap_or_default()
            ),
            file_prefix: "workflow",
            workspace_root: &self.workspace_root,
            session_id: self.database.id().as_str(),
        }
        .attach_to(result, context)
        .await
    }

    fn base(&self, call: &ToolCall, outcome: ExecutionOutcome, output: String) -> ToolResult {
        ToolResult::new(call, outcome, EffectOutcome::None).with_output(output)
    }
}
