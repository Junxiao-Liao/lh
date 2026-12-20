use std::{
    path::PathBuf,
    sync::{Arc, RwLock},
};

use rust_i18n::t;
use serde_json::{Value as Json, json};

use crate::{
    configuration::SharedConfiguration,
    provider::{Provider, ProviderFactory, ToolCall},
    session_events::{EventSink, ResearchDepth, ResearchRunId, ResearchRunState},
    store::SessionId,
    tools::{
        DEFAULT_OUTPUT_LIMITS, EffectOutcome, ExecutionLocation, ExecutionOutcome, Termination,
        Tool, ToolCallContext, ToolRegistry, ToolResult, bound_head,
    },
};

use super::{
    listing::list_research_runs,
    passage_io::read_retained_passage,
    runner::{self, ResearchRunRequest, ResearchUsageRecorder},
    strings::INVALID_ARGUMENTS,
    types::{PassageId, ResearchLaunch},
};

pub struct ResearchTool {
    workspace_root: PathBuf,
    parent_session_id: SessionId,
    provider: Arc<dyn Provider>,
    model: Arc<RwLock<String>>,
    thinking: f64,
    provider_factory: Option<ProviderFactory>,
    configuration: SharedConfiguration,
    tools: Arc<ToolRegistry>,
    events: Arc<dyn EventSink>,
    usage_recorder: Option<Arc<dyn ResearchUsageRecorder>>,
}

impl ResearchTool {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        workspace_root: PathBuf,
        parent_session_id: SessionId,
        provider: Arc<dyn Provider>,
        model: Arc<RwLock<String>>,
        thinking: f64,
        provider_factory: Option<ProviderFactory>,
        configuration: SharedConfiguration,
        tools: Arc<ToolRegistry>,
        events: Arc<dyn EventSink>,
        usage_recorder: Option<Arc<dyn ResearchUsageRecorder>>,
    ) -> Self {
        Self {
            workspace_root,
            parent_session_id,
            provider,
            model,
            thinking,
            provider_factory,
            configuration,
            tools,
            events,
            usage_recorder,
        }
    }

    fn base(&self, call: &ToolCall, outcome: ExecutionOutcome, output: String) -> ToolResult {
        ToolResult {
            execution_location: ExecutionLocation::Host,
            call_id: call.call_id.clone(),
            tool_name: "research".to_owned(),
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

enum ParsedAction {
    Run(ResearchLaunch),
    ReadPassage {
        run_id: ResearchRunId,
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
                .ok_or_else(|| format!("{field} must be an array of tool names"))?;
            let mut names = Vec::with_capacity(array.len());
            for item in array {
                let text = item
                    .as_str()
                    .filter(|name| !name.trim().is_empty())
                    .ok_or_else(|| format!("{field} entries must be non-empty strings"))?;
                names.push(text.trim().to_owned());
            }
            Ok(Some(names))
        }
    }
}

fn parse_arguments(text: &str, parent_session_id: &SessionId) -> Result<ParsedAction, String> {
    let value: Json = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let action = value.get("action").and_then(Json::as_str).unwrap_or("run");
    match action {
        "list" => Ok(ParsedAction::List),
        "read_passage" => {
            let run_id_raw = value
                .get("run_id")
                .and_then(Json::as_str)
                .ok_or_else(|| "run_id is required for read_passage".to_owned())?;
            let passage_id_raw = value
                .get("passage_id")
                .and_then(Json::as_str)
                .ok_or_else(|| "passage_id is required for read_passage".to_owned())?;
            let run_id = ResearchRunId::new(run_id_raw).map_err(|error| error.to_string())?;
            let passage_id = PassageId::new(passage_id_raw).map_err(|error| error.to_string())?;
            Ok(ParsedAction::ReadPassage { run_id, passage_id })
        }
        "run" | "start" | "resume" => {
            let resume = match value.get("resume").filter(|entry| !entry.is_null()) {
                Some(entry) => {
                    let raw = entry
                        .as_str()
                        .filter(|id| !id.is_empty())
                        .ok_or_else(|| "resume must be a non-empty run id".to_owned())?;
                    Some(ResearchRunId::new(raw).map_err(|error| error.to_string())?)
                }
                None => None,
            };
            let question = match value.get("question").filter(|entry| !entry.is_null()) {
                Some(entry) => Some(
                    entry
                        .as_str()
                        .map(str::trim)
                        .filter(|q| !q.is_empty())
                        .ok_or_else(|| "question must be a non-empty string".to_owned())?
                        .to_owned(),
                ),
                None => None,
            };
            if resume.is_none() && question.is_none() {
                return Err("either question or resume is required".to_owned());
            }
            let depth = match value.get("depth").filter(|entry| !entry.is_null()) {
                Some(entry) => {
                    let raw = entry.as_str().ok_or_else(|| {
                        "depth must be quick, standard, deep, or very_deep".to_owned()
                    })?;
                    Some(ResearchDepth::parse(raw).ok_or_else(|| {
                        format!("invalid depth {raw}: expected quick, standard, deep, or very_deep")
                    })?)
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
                        .ok_or_else(|| "parallel must be a boolean".to_owned())?,
                ),
                None => None,
            };
            let token_budget = match value.get("token_budget").filter(|entry| !entry.is_null()) {
                Some(entry) => Some(
                    entry
                        .as_u64()
                        .filter(|budget| *budget > 0)
                        .ok_or_else(|| "token_budget must be a positive integer".to_owned())?,
                ),
                None => None,
            };
            let search_tools = parse_string_list(&value, "search_tools")?;
            let fetch_tools = parse_string_list(&value, "fetch_tools")?;
            Ok(ParsedAction::Run(ResearchLaunch {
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
        other => Err(format!(
            "unknown action {other}: expected run, resume, read_passage, or list"
        )),
    }
}

#[async_trait::async_trait]
impl Tool for ResearchTool {
    fn name(&self) -> &str {
        "research"
    }

    fn description(&self) -> &str {
        "Run, resume, list, or inspect offline evidence from a standalone research run. \
         Supports depth presets (quick, standard, deep, very_deep), optional parent context, \
         run-wide token budget with synthesis reserve, configurable multi-backend search/fetch \
         extension tools plus workspace read, and offline claim-to-passage citation verification."
    }

    fn input_schema(&self) -> Json {
        json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["run", "resume", "read_passage", "list"],
                    "description": "Run (default), resume by run ID, list runs, or read a retained passage by run ID and passage ID."
                },
                "question": {
                    "type": "string",
                    "minLength": 1,
                    "description": "Research question to investigate (required when starting a new run)."
                },
                "depth": {
                    "type": "string",
                    "enum": ["quick", "standard", "deep", "very_deep"],
                    "description": "Selectable depth preset controlling rounds, scouts and token budget."
                },
                "context": {
                    "type": "string",
                    "description": "Optional context passed from the current session into the standalone run."
                },
                "resume": {
                    "type": "string",
                    "minLength": 1,
                    "description": "Standalone research run_id to resume without duplicate work or charges."
                },
                "parallel": {
                    "type": "boolean",
                    "description": "Override whether parallel read-only scouts run concurrently."
                },
                "token_budget": {
                    "type": "integer",
                    "description": "Optional explicit run-wide token budget override."
                },
                "search_tools": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional ordered list of registered search tool names."
                },
                "fetch_tools": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional ordered list of registered fetch tool names."
                },
                "run_id": {
                    "type": "string",
                    "description": "Run id for read_passage."
                },
                "passage_id": {
                    "type": "string",
                    "description": "Passage id (p-<8hex>) for offline read_passage."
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
                    ExecutionOutcome::Failed,
                    t!(INVALID_ARGUMENTS, detail = detail.as_str()).to_string(),
                );
            }
        };
        match parsed {
            ParsedAction::List => {
                let runs = list_research_runs(&self.workspace_root).await;
                if runs.is_empty() {
                    return self.base(
                        call,
                        ExecutionOutcome::Completed,
                        "No standalone research runs recorded in this workspace.".to_owned(),
                    );
                }
                let lines: Vec<String> = runs
                    .into_iter()
                    .map(|run| {
                        let stop = run
                            .stop_reason
                            .map(|reason| reason.as_str())
                            .unwrap_or("active");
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
                let model = self
                    .model
                    .read()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .clone();
                let outcome = runner::run(ResearchRunRequest {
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
                })
                .await;
                match outcome {
                    Ok(outcome) => {
                        if outcome.state == ResearchRunState::Interrupted {
                            let mut result = self.base(
                                call,
                                ExecutionOutcome::Failed,
                                format!(
                                    "Research {} interrupted ({}/{} tokens, {} passages retained). Resume with resume=\"{}\".",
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
    }
}
