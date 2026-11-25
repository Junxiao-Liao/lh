use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

use serde_json::{Value as Json, json};

use lh_core::{
    EffectOutcome, ExecutionLocation, ExecutionOutcome, FailClosedReviewer, ModelRequest,
    ModelResponse, NullEventSink, Provider, ProviderError, ResearchDepth, ResearchLaunch,
    ResponseFormat, SessionCapabilities, SessionId, SharedConfiguration, TimestampMs, Tool,
    ToolCall, ToolCallContext, ToolRegistry, ToolResult, ToolRole, UnavailableAnswerer, bootstrap,
};

use super::harness::{
    ResearchFixture, ScriptedProvider, StubFetchTool, response_with_tokens, stage_of,
};

struct RoleSearchTool {
    name: String,
    role: ToolRole,
    calls: Arc<AtomicUsize>,
    fail_first: bool,
    body: Json,
}

#[async_trait::async_trait]
impl Tool for RoleSearchTool {
    fn name(&self) -> &str {
        &self.name
    }

    fn description(&self) -> &str {
        "role-tagged web search"
    }

    fn input_schema(&self) -> Json {
        json!({"type": "object"})
    }

    fn role(&self) -> ToolRole {
        self.role
    }

    async fn execute(&self, call: &ToolCall, _ctx: &ToolCallContext<'_>) -> ToolResult {
        let count = self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_first && count == 0 {
            return ToolResult {
                execution_location: ExecutionLocation::Host,
                call_id: call.call_id.clone(),
                tool_name: self.name.clone(),
                operation: call.arguments.clone(),
                execution_outcome: ExecutionOutcome::Failed,
                effect_outcome: EffectOutcome::None,
                termination: None,
                exit_code: None,
                bounded_output: Some("HTTP 429 transient rate limit".to_owned()),
                omission: None,
                output_file: None,
                output_unavailable: false,
                served: None,
                files: None,
                edit_mode: None,
                image: None,
                task: None,
                child: None,
            };
        }
        ToolResult {
            execution_location: ExecutionLocation::Host,
            call_id: call.call_id.clone(),
            tool_name: self.name.clone(),
            operation: call.arguments.clone(),
            execution_outcome: ExecutionOutcome::Completed,
            effect_outcome: EffectOutcome::None,
            termination: None,
            exit_code: None,
            bounded_output: Some(self.body.to_string()),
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

#[tokio::test]
async fn auto_discovery_extra_metadata_hit_content_transient_retry_and_json_retry_work() {
    let mut fixture = ResearchFixture::new().await;
    let search_calls = Arc::new(AtomicUsize::new(0));
    let search = Arc::new(RoleSearchTool {
        name: "tavily_search".to_owned(),
        role: ToolRole::WebSearch,
        calls: Arc::clone(&search_calls),
        fail_first: true,
        body: json!({
            "scope": "web",
            "exhaustive": false,
            "provider": "tavily",
            "query_time_ms": 37,
            "answer": "extra metadata ignored cleanly",
            "results": [{
                "url": "https://docs.example/full",
                "title": "Full Content Hit",
                "snippet": "short snippet",
                "content": "Full body content returned directly by search without needing a fetch."
            }]
        }),
    });
    let fetch = Arc::new(StubFetchTool::new("unused_fetch", vec![]));
    fixture.register_tool(search);
    fixture.register_tool(fetch.clone());
    fixture.set_config("thinking", "0.75").await;

    let plan_attempts = Arc::new(AtomicUsize::new(0));
    let gather_round = Arc::new(AtomicUsize::new(0));
    let seen_thinking = Arc::new(Mutex::new(Vec::<f64>::new()));
    let seen_formats = Arc::new(Mutex::new(Vec::<Option<ResponseFormat>>::new()));

    let plan_attempts_c = Arc::clone(&plan_attempts);
    let gather_round_c = Arc::clone(&gather_round);
    let seen_thinking_c = Arc::clone(&seen_thinking);
    let seen_formats_c = Arc::clone(&seen_formats);

    let provider = Arc::new(ScriptedProvider::new(move |_, req: &ModelRequest| {
        seen_thinking_c.lock().unwrap().push(req.thinking);
        seen_formats_c.lock().unwrap().push(req.response_format.clone());
        match stage_of(req) {
            "plan" => {
                if plan_attempts_c.fetch_add(1, Ordering::SeqCst) == 0 {
                    Ok(response_with_tokens("not valid json at all", 10, 5))
                } else {
                    Ok(response_with_tokens(
                        r#"{"outline":["Findings"],"gaps":[{"id":"g1","description":"Check content","priority":1}]}"#,
                        20,
                        10,
                    ))
                }
            }
            "gather" => {
                let round = gather_round_c.fetch_add(1, Ordering::SeqCst);
                let query = if round == 0 { "first try" } else { "second try" };
                Ok(response_with_tokens(
                    &json!({"searches":[{"query": query}],"fetches":[],"reads":[]}).to_string(),
                    20,
                    10,
                ))
            }
            "reflect" => {
                let user = match req.messages.first() {
                    Some(lh_core::ModelMessage::User { text }) => text.as_str(),
                    _ => "",
                };
                if user.contains("Full body content") {
                    Ok(response_with_tokens(
                        r#"{"answered_gap_ids":["g1"],"unanswerable":false,"reason":"got it","new_gaps":[],"gap_notes":{}}"#,
                        20,
                        10,
                    ))
                } else {
                    Ok(response_with_tokens(
                        r#"{"answered_gap_ids":[],"unanswerable":false,"reason":"retry search","new_gaps":[],"gap_notes":{}}"#,
                        20,
                        10,
                    ))
                }
            }
            "synthesize" => {
                let user = match req.messages.first() {
                    Some(lh_core::ModelMessage::User { text }) => text.as_str(),
                    _ => "",
                };
                let passage_id = user
                    .split("=== ")
                    .nth(1)
                    .and_then(|s| s.split_whitespace().next())
                    .unwrap();
                Ok(response_with_tokens(
                    &json!({
                        "summary": "Direct content retained.",
                        "sections": [{
                            "heading": "Findings",
                            "claims": [{
                                "text": "Full body content returned directly by search without needing a fetch.",
                                "citations": [{ "passage_id": passage_id }]
                            }]
                        }],
                        "limitations": []
                    })
                    .to_string(),
                    30,
                    20,
                ))
            }
            "verify" => Ok(response_with_tokens(
                r#"{"verdicts":[{"claim_index":0,"verdict":"supported","rationale":"exact"}]}"#,
                15,
                5,
            )),
            other => panic!("unexpected stage {other}"),
        }
    }));

    let outcome = fixture
        .run_research(
            provider,
            ResearchLaunch {
                resume: None,
                question: Some("Does hit.content avoid fetch?".to_owned()),
                depth: Some(ResearchDepth::Standard),
                context_brief: None,
                parent_session_id: None,
                parallel: Some(false),
                token_budget: Some(10_000),
                search_tools: None,
                fetch_tools: None,
            },
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .unwrap();

    assert_eq!(plan_attempts.load(Ordering::SeqCst), 2);
    assert_eq!(search_calls.load(Ordering::SeqCst), 2);
    assert_eq!(fetch.total_calls(), 0);
    assert_eq!(outcome.passages_retained, 1);
    assert!(seen_thinking.lock().unwrap().iter().all(|t| (*t - 0.75).abs() < 1e-9));
    assert!(
        seen_formats
            .lock()
            .unwrap()
            .iter()
            .all(|f| *f == Some(ResponseFormat::JsonObject))
    );
}

struct SessionResearchProvider;

#[async_trait::async_trait]
impl Provider for SessionResearchProvider {
    async fn complete(&self, req: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        match stage_of(req) {
            "plan" => Ok(response_with_tokens(
                r#"{"outline":["Summary"],"gaps":[{"id":"g1","description":"Check","priority":1}]}"#,
                40,
                20,
            )),
            "gather" => Ok(response_with_tokens(
                r#"{"searches":[],"fetches":[],"reads":[]}"#,
                30,
                10,
            )),
            "reflect" => Ok(response_with_tokens(
                r#"{"answered_gap_ids":["g1"],"unanswerable":false,"reason":"done","new_gaps":[],"gap_notes":{}}"#,
                30,
                10,
            )),
            "synthesize" => Ok(response_with_tokens(
                r#"{"summary":"Done","sections":[],"limitations":["none"]}"#,
                50,
                25,
            )),
            other => panic!("unexpected stage {other}"),
        }
    }
}

#[tokio::test]
async fn research_spend_persists_in_parent_session_request_usage_across_reopen() {
    let base = std::env::temp_dir().join(format!(
        "lh-research-parent-usage-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let root = base.join("project");
    let home = base.join("home");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    lh_core::ensure_state_tree(&root).unwrap();
    let session_id = SessionId::new("parent-research-usage").unwrap();

    let runner = bootstrap::open_runner(
        &root,
        bootstrap::open_project_database(&root),
        &session_id,
        SessionCapabilities {
            provider: Arc::new(SessionResearchProvider),
            reviewer: Arc::new(FailClosedReviewer),
            answerer: Arc::new(UnavailableAnswerer),
            asker: Arc::new(lh_core::UnavailableAsker),
            tools: ToolRegistry::new(),
            extensions: None,
            events: Arc::new(NullEventSink),
            model: "stub/model".to_owned(),
            thinking: 0.25,
            configuration: SharedConfiguration::new(lh_core::Configuration::default()),
            catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(&home)),
            apply_provider: None,
            apply_model: None,
            provider_factory: None,
        },
        TimestampMs(1),
    )
    .await
    .unwrap();

    runner
        .run_research(
            ResearchLaunch {
                resume: None,
                question: Some("Persist usage?".to_owned()),
                depth: Some(ResearchDepth::Quick),
                context_brief: None,
                parent_session_id: None,
                parallel: Some(false),
                token_budget: Some(10_000),
                search_tools: None,
                fetch_tools: None,
            },
            TimestampMs(2),
        )
        .await
        .unwrap();
    let totals_before = runner.usage_totals().await.unwrap();
    assert_eq!(totals_before.research.requests, 4);
    assert_eq!(totals_before.research.uncached_input, 150);
    assert_eq!(totals_before.research.output, 65);
    drop(runner);

    let reopened = bootstrap::open_runner(
        &root,
        bootstrap::open_project_database(&root),
        &session_id,
        SessionCapabilities {
            provider: Arc::new(SessionResearchProvider),
            reviewer: Arc::new(FailClosedReviewer),
            answerer: Arc::new(UnavailableAnswerer),
            asker: Arc::new(lh_core::UnavailableAsker),
            tools: ToolRegistry::new(),
            extensions: None,
            events: Arc::new(NullEventSink),
            model: "stub/model".to_owned(),
            thinking: 0.25,
            configuration: SharedConfiguration::new(lh_core::Configuration::default()),
            catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(&home)),
            apply_provider: None,
            apply_model: None,
            provider_factory: None,
        },
        TimestampMs(3),
    )
    .await
    .unwrap();
    let totals_after = reopened.usage_totals().await.unwrap();
    assert_eq!(totals_after.research, totals_before.research);
    let _ = std::fs::remove_dir_all(&base);
}
