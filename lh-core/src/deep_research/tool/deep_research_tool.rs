use std::{
    path::PathBuf,
    sync::{Arc, RwLock},
};

use rust_i18n::t;
use serde_json::{Value as Json, json};

use crate::{
    configuration::SharedConfiguration,
    provider::{Provider, ProviderFactory, ToolCall},
    session_events::{DeepResearchDepth, DeepResearchRunId, DeepResearchRunState, EventSink},
    store::SessionId,
    tools::{
        DEFAULT_OUTPUT_LIMITS, EffectOutcome, ExecutionLocation, ExecutionOutcome, Termination,
        Tool, ToolCallContext, ToolRegistry, ToolResult, bound_head,
    },
};

use crate::deep_research::{
    listing::list_deep_research_runs,
    passage_io::read_retained_passage,
    runner::{self, DeepResearchRunRequest, DeepResearchUsageRecorder},
    strings::{
        ARG_DEPTH_INVALID, ARG_DEPTH_TYPE, ARG_PARALLEL_BOOL, ARG_PASSAGE_ID_REQUIRED,
        ARG_QUESTION_NONNULL, ARG_QUESTION_OR_RESUME, ARG_RESUME_NONEMPTY, ARG_RUN_ID_REQUIRED,
        ARG_TOKEN_BUDGET, ARG_TOOL_LIST, ARG_TOOL_LIST_ENTRIES, ARG_UNKNOWN_ACTION,
        ARG_UNKNOWN_KEYS, INVALID_ARGUMENTS,
    },
    types::{DeepResearchLaunch, PassageId},
};

pub(crate) struct DeepResearchTool {
    workspace_root: PathBuf,
    parent_session_id: SessionId,
    provider: Arc<dyn Provider>,
    model: Arc<RwLock<String>>,
    thinking: f64,
    provider_factory: Option<ProviderFactory>,
    configuration: SharedConfiguration,
    tools: Arc<ToolRegistry>,
    events: Arc<dyn EventSink>,
    usage_recorder: Option<Arc<dyn DeepResearchUsageRecorder>>,
}

pub(crate) struct DeepResearchToolSpec {
    pub workspace_root: PathBuf,
    pub parent_session_id: SessionId,
    pub provider: Arc<dyn Provider>,
    pub model: Arc<RwLock<String>>,
    pub thinking: f64,
    pub provider_factory: Option<ProviderFactory>,
    pub configuration: SharedConfiguration,
    pub tools: Arc<ToolRegistry>,
    pub events: Arc<dyn EventSink>,
    pub usage_recorder: Option<Arc<dyn DeepResearchUsageRecorder>>,
}

impl DeepResearchTool {
    pub(crate) fn new(spec: DeepResearchToolSpec) -> Self {
        Self {
            workspace_root: spec.workspace_root,
            parent_session_id: spec.parent_session_id,
            provider: spec.provider,
            model: spec.model,
            thinking: spec.thinking,
            provider_factory: spec.provider_factory,
            configuration: spec.configuration,
            tools: spec.tools,
            events: spec.events,
            usage_recorder: spec.usage_recorder,
        }
    }

    fn base(&self, call: &ToolCall, outcome: ExecutionOutcome, output: String) -> ToolResult {
        ToolResult {
            execution_location: ExecutionLocation::Host,
            call_id: call.call_id.clone(),
            tool_name: "deep_research".to_owned(),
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
            duration_ms: None,
        }
    }
}

enum ParsedAction {
    Run(DeepResearchLaunch),
    ReadPassage {
        run_id: DeepResearchRunId,
        passage_id: PassageId,
    },
    List,
}

fn parse_string_list(value: &Json, field: &str) -> Result<Option<Vec<String>>, String> {
    match value.get(field).filter(|entry| !entry.is_null()) {
        None => Ok(None),
        Some(entry) => {
            let array = entry
                .as_array()
                .ok_or_else(|| t!(ARG_TOOL_LIST, field = field).to_string())?;
            let mut names = Vec::with_capacity(array.len());
            for item in array {
                let text = item
                    .as_str()
                    .filter(|name| !name.trim().is_empty())
                    .ok_or_else(|| t!(ARG_TOOL_LIST_ENTRIES, field = field).to_string())?;
                names.push(text.trim().to_owned());
            }
            Ok(Some(names))
        }
    }
}

const ALLOWED_KEYS: [&str; 11] = [
    "action",
    "context",
    "depth",
    "fetch_tools",
    "parallel",
    "passage_id",
    "question",
    "resume",
    "run_id",
    "search_tools",
    "token_budget",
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

fn parse_arguments(text: &str, parent_session_id: &SessionId) -> Result<ParsedAction, String> {
    let value: Json = serde_json::from_str(text).map_err(|error| error.to_string())?;
    reject_unknown_keys(&value)?;
    let action = value.get("action").and_then(Json::as_str).unwrap_or("run");
    match action {
        "list" => Ok(ParsedAction::List),
        "read_passage" => {
            let run_id_raw = value
                .get("run_id")
                .and_then(Json::as_str)
                .ok_or_else(|| t!(ARG_RUN_ID_REQUIRED).to_string())?;
            let passage_id_raw = value
                .get("passage_id")
                .and_then(Json::as_str)
                .ok_or_else(|| t!(ARG_PASSAGE_ID_REQUIRED).to_string())?;
            let run_id = DeepResearchRunId::new(run_id_raw).map_err(|error| error.to_string())?;
            let passage_id = PassageId::new(passage_id_raw).map_err(|error| error.to_string())?;
            Ok(ParsedAction::ReadPassage { run_id, passage_id })
        }
        "run" | "resume" => {
            let resume = match value.get("resume").filter(|entry| !entry.is_null()) {
                Some(entry) => {
                    let raw = entry
                        .as_str()
                        .filter(|id| !id.is_empty())
                        .ok_or_else(|| t!(ARG_RESUME_NONEMPTY).to_string())?;
                    Some(DeepResearchRunId::new(raw).map_err(|error| error.to_string())?)
                }
                None => None,
            };
            let question = match value.get("question").filter(|entry| !entry.is_null()) {
                Some(entry) => Some(
                    entry
                        .as_str()
                        .map(str::trim)
                        .filter(|q| !q.is_empty())
                        .ok_or_else(|| t!(ARG_QUESTION_NONNULL).to_string())?
                        .to_owned(),
                ),
                None => None,
            };
            if resume.is_none() && question.is_none() {
                return Err(t!(ARG_QUESTION_OR_RESUME).to_string());
            }
            let depth = match value.get("depth").filter(|entry| !entry.is_null()) {
                Some(entry) => {
                    let raw = entry
                        .as_str()
                        .ok_or_else(|| t!(ARG_DEPTH_TYPE).to_string())?;
                    Some(
                        DeepResearchDepth::parse(raw)
                            .ok_or_else(|| t!(ARG_DEPTH_INVALID, value = raw).to_string())?,
                    )
                }
                None => None,
            };
            let context_brief = value
                .get("context")
                .and_then(Json::as_str)
                .map(str::trim)
                .filter(|ctx| !ctx.is_empty())
                .map(str::to_owned);
            let parallel = match value.get("parallel").filter(|entry| !entry.is_null()) {
                Some(entry) => Some(
                    entry
                        .as_bool()
                        .ok_or_else(|| t!(ARG_PARALLEL_BOOL).to_string())?,
                ),
                None => None,
            };
            let token_budget = match value.get("token_budget").filter(|entry| !entry.is_null()) {
                Some(entry) => Some(
                    entry
                        .as_u64()
                        .filter(|budget| *budget > 0)
                        .ok_or_else(|| t!(ARG_TOKEN_BUDGET).to_string())?,
                ),
                None => None,
            };
            let search_tools = parse_string_list(&value, "search_tools")?;
            let fetch_tools = parse_string_list(&value, "fetch_tools")?;
            Ok(ParsedAction::Run(DeepResearchLaunch {
                resume,
                question,
                depth,
                context_brief,
                parent_session_id: Some(parent_session_id.clone()),
                parallel,
                token_budget,
                search_tools,
                fetch_tools,
            }))
        }
        other => Err(t!(ARG_UNKNOWN_ACTION, action = other).to_string()),
    }
}

#[async_trait::async_trait]
impl Tool for DeepResearchTool {
    fn name(&self) -> &str {
        "deep_research"
    }

    fn description(&self) -> &str {
        crate::prompts::deep_research_tool_definition().description()
    }

    fn input_schema(&self) -> Json {
        let definition = crate::prompts::deep_research_tool_definition();
        json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["run", "resume", "read_passage", "list"],
                    "description": definition.param("action")
                },
                "question": {
                    "type": "string",
                    "minLength": 1,
                    "description": definition.param("question")
                },
                "depth": {
                    "type": "string",
                    "enum": ["quick", "standard", "deep", "very_deep"],
                    "description": definition.param("depth")
                },
                "context": {
                    "type": "string",
                    "description": definition.param("context")
                },
                "resume": {
                    "type": "string",
                    "minLength": 1,
                    "description": definition.param("resume")
                },
                "parallel": {
                    "type": "boolean",
                    "description": definition.param("parallel")
                },
                "token_budget": {
                    "type": "integer",
                    "description": definition.param("token_budget")
                },
                "search_tools": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": definition.param("search_tools")
                },
                "fetch_tools": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": definition.param("fetch_tools")
                },
                "run_id": {
                    "type": "string",
                    "description": definition.param("run_id")
                },
                "passage_id": {
                    "type": "string",
                    "description": definition.param("passage_id")
                }
            },
            "additionalProperties": false,
            "anyOf": [
                { "type": "object", "required": ["question"] },
                { "type": "object", "required": ["resume"] },
                {
                    "type": "object",
                    "properties": { "action": { "type": "string", "enum": ["list"] } },
                    "required": ["action"]
                },
                {
                    "type": "object",
                    "properties": { "action": { "type": "string", "enum": ["read_passage"] } },
                    "required": ["action", "run_id", "passage_id"]
                }
            ]
        })
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let parsed = match parse_arguments(&call.arguments, &self.parent_session_id) {
            Ok(parsed) => parsed,
            Err(detail) => {
                return self.base(
                    call,
                    ExecutionOutcome::Rejected,
                    t!(INVALID_ARGUMENTS, detail = detail.as_str()).to_string(),
                );
            }
        };
        match parsed {
            ParsedAction::List => {
                let runs = Box::pin(list_deep_research_runs(&self.workspace_root)).await;
                if runs.is_empty() {
                    return self.base(
                        call,
                        ExecutionOutcome::Completed,
                        "No standalone deep research runs recorded in this workspace.".to_owned(),
                    );
                }
                let lines: Vec<String> = runs
                    .into_iter()
                    .map(|run| {
                        let stop = run.stop_reason.map_or("active", |reason| reason.as_str());
                        format!(
                            "- {} [{} / {} / {}]: {}",
                            run.run_id.as_str(),
                            run.depth.as_str(),
                            run.state.as_str(),
                            stop,
                            run.question
                        )
                    })
                    .collect();
                self.base(call, ExecutionOutcome::Completed, lines.join("\n"))
            }
            ParsedAction::ReadPassage { run_id, passage_id } => {
                match read_retained_passage(&self.workspace_root, &run_id, &passage_id).await {
                    Ok(passage) => {
                        let body = format!(
                            "[{}] {} ({})\n\n{}",
                            passage.record.passage_id.as_str(),
                            passage.record.canonical_locator,
                            passage.record.excerpt_span,
                            passage.text
                        );
                        self.base(call, ExecutionOutcome::Completed, body)
                    }
                    Err(error) => self.base(call, ExecutionOutcome::Failed, error.to_string()),
                }
            }
            ParsedAction::Run(launch) => {
                let outcome = self.execute_run(launch, context).await;
                self.format_run_outcome(call, outcome)
            }
        }
    }
}

impl DeepResearchTool {
    async fn execute_run(
        &self,
        launch: DeepResearchLaunch,
        context: &ToolCallContext<'_>,
    ) -> Result<crate::deep_research::DeepResearchOutcome, crate::deep_research::DeepResearchError>
    {
        let model = self
            .model
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        Box::pin(runner::run(DeepResearchRunRequest {
            workspace_root: self.workspace_root.clone(),
            launch,
            provider: Arc::clone(&self.provider),
            model,
            thinking: self.thinking,
            provider_factory: self.provider_factory.clone(),
            configuration: self.configuration.clone(),
            tools: Arc::clone(&self.tools),
            approver: context.approval,
            call_entry: context.call_entry,
            output: context.output,
            events: Arc::clone(&self.events),
            usage_recorder: self.usage_recorder.clone(),
            interrupt: Arc::clone(&context.interrupt),
            cancel: context.cancel.child_token(),
            now: context.now,
        }))
        .await
    }

    fn format_run_outcome(
        &self,
        call: &ToolCall,
        outcome: Result<
            crate::deep_research::DeepResearchOutcome,
            crate::deep_research::DeepResearchError,
        >,
    ) -> ToolResult {
        match outcome {
            Ok(outcome) => {
                if outcome.state == DeepResearchRunState::Interrupted {
                    let mut result = self.base(
                        call,
                        ExecutionOutcome::Failed,
                        format!(
                            "Deep research {} interrupted ({}/{} tokens, {} passages retained). Resume with resume=\"{}\".",
                            outcome.run_id.as_str(),
                            outcome.tokens_spent,
                            outcome.token_budget,
                            outcome.passages_retained,
                            outcome.run_id.as_str()
                        ),
                    );
                    result.termination = Some(Termination::Interrupted);
                    result.effect_outcome = EffectOutcome::Possible;
                    return result;
                }
                if outcome.state == DeepResearchRunState::Failed {
                    let mut result = self.base(
                        call,
                        ExecutionOutcome::Failed,
                        format!(
                            "Deep research {} failed ({}/{} tokens, {} passages retained). Resume with resume=\"{}\".",
                            outcome.run_id.as_str(),
                            outcome.tokens_spent,
                            outcome.token_budget,
                            outcome.passages_retained,
                            outcome.run_id.as_str()
                        ),
                    );
                    result.effect_outcome = EffectOutcome::Possible;
                    return result;
                }
                let bounded = bound_head(&outcome.report_markdown, &DEFAULT_OUTPUT_LIMITS);
                let mut result = self.base(
                    call,
                    ExecutionOutcome::Completed,
                    bounded.text.unwrap_or_default(),
                );
                result.effect_outcome = EffectOutcome::None;
                result
            }
            Err(error) => self.base(call, ExecutionOutcome::Failed, error.to_string()),
        }
    }
}
