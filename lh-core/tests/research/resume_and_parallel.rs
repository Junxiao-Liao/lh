use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use serde_json::json;

use lh_core::{ResearchDepth, ResearchLaunch, ResearchRunState, StopReason};

use super::harness::{
    ResearchFixture, ScriptedProvider, StubFetchTool, StubSearchTool, response_with_tokens,
    stage_of,
};

#[tokio::test]
async fn forced_interruption_resumes_without_duplicate_work_or_charges() {
    let mut fixture = ResearchFixture::new().await;
    let search = Arc::new(StubSearchTool::ok(
        "web_search",
        json!([{"url": "https://resume.example/doc", "title": "Resume Doc", "snippet": "S"}]),
    ));
    let fetch = Arc::new(StubFetchTool::new(
        "web_fetch",
        vec![(
            "https://resume.example/doc",
            200,
            "Resume Doc",
            "Resumed runs keep completed steps and never double-charge tokens.",
        )],
    ));
    fixture.register_tool(search.clone());
    fixture.register_tool(fetch.clone());
    fixture.set_config("research.search_tools", "web_search").await;
    fixture.set_config("research.fetch_tools", "web_fetch").await;

    let interrupt = Arc::new(AtomicBool::new(false));
    let interrupt_trigger = Arc::clone(&interrupt);
    let provider_first = Arc::new(ScriptedProvider::new(move |_, req| match stage_of(req) {
        "plan" => Ok(response_with_tokens(
            r#"{"outline":["Resume"],"gaps":[{"id":"g1","description":"Resume rules","priority":1}]}"#,
            100,
            50,
        )),
        "gather" => {
            Ok(response_with_tokens(
                r#"{"searches":[{"query":"resume rules"}],"fetches":[],"reads":[]}"#,
                120,
                30,
            ))
        }
        "reflect" => {
            interrupt_trigger.store(true, Ordering::SeqCst);
            Ok(response_with_tokens(
                r#"{"answered_gap_ids":["g1"],"unanswerable":false,"reason":"done","new_gaps":[],"gap_notes":{}}"#,
                80,
                20,
            ))
        }
        other => panic!("unexpected stage during interrupted run: {other}"),
    }));

    let interrupted = fixture
        .run_research(
            provider_first.clone(),
            ResearchLaunch {
                resume: None,
                question: Some("How does resume work?".to_owned()),
                depth: Some(ResearchDepth::Standard),
                context_brief: None,
                parent_session_id: None,
                parallel: Some(false),
                token_budget: Some(10_000),
                search_tools: None,
                fetch_tools: None,
            },
            Arc::clone(&interrupt),
        )
        .await
        .unwrap();

    assert_eq!(interrupted.state, ResearchRunState::Interrupted);
    assert_eq!(interrupted.stop_reason, StopReason::Interrupted);
    assert_eq!(interrupted.passages_retained, 1);
    let tokens_before_resume = interrupted.tokens_spent;
    assert_eq!(tokens_before_resume, 400);
    assert_eq!(search.call_count(), 1);
    assert_eq!(fetch.total_calls(), 1);

    let provider_resume = Arc::new(ScriptedProvider::new(|_, req| match stage_of(req) {
        "plan" | "gather" => panic!("resumed run must not re-execute completed plan or gather"),
        "reflect" => panic!("resumed run must not re-execute completed reflect"),
        "synthesize" => {
            let prompt = match req.messages.first() {
                Some(lh_core::ModelMessage::User { text }) => text.clone(),
                _ => String::new(),
            };
            let passage_id = prompt
                .split("=== ")
                .nth(1)
                .and_then(|part| part.split_whitespace().next())
                .unwrap()
                .to_owned();
            let body = json!({
                "summary": "Resumed cleanly",
                "sections": [{
                    "heading": "Resume",
                    "claims": [{
                        "text": "Resumed runs keep completed steps and never double-charge tokens.",
                        "citations": [{ "passage_id": passage_id }]
                    }]
                }],
                "limitations": []
            });
            Ok(response_with_tokens(&body.to_string(), 90, 30))
        }
        "verify" => Ok(response_with_tokens(
            r#"{"verdicts":[{"claim_index":0,"verdict":"supported","rationale":"exact"}]}"#,
            30,
            10,
        )),
        other => panic!("unexpected stage during resume: {other}"),
    }));

    let resumed = fixture
        .run_research(
            provider_resume.clone(),
            ResearchLaunch {
                resume: Some(interrupted.run_id.clone()),
                question: None,
                depth: None,
                context_brief: None,
                parent_session_id: None,
                parallel: None,
                token_budget: None,
                search_tools: None,
                fetch_tools: None,
            },
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .unwrap();

    assert_eq!(resumed.run_id, interrupted.run_id);
    assert_eq!(resumed.state, ResearchRunState::Completed);
    assert_eq!(resumed.stop_reason, StopReason::AnsweredGaps);
    assert_eq!(resumed.tokens_spent, tokens_before_resume + 120 + 40);
    assert_eq!(search.call_count(), 1);
    assert_eq!(fetch.total_calls(), 1);
    assert_eq!(provider_resume.call_count(), 2);
    assert!(resumed.verification.all_supported());
}

#[tokio::test]
async fn sequential_and_parallel_scouts_preserve_budget_dedup_and_citations() {
    for parallel in [false, true] {
        let mut fixture = ResearchFixture::new().await;
        let fetch = Arc::new(
            StubFetchTool::new(
                "web_fetch",
                vec![
                    (
                        "https://shared.example/common",
                        200,
                        "Common",
                        "Shared evidence seen by both scouts.",
                    ),
                    (
                        "https://shared.example/b",
                        200,
                        "Doc B",
                        "Second gap specific evidence.",
                    ),
                ],
            )
            .with_delay_ms(15),
        );
        fixture.register_tool(fetch.clone());
        fixture.set_config("research.fetch_tools", "web_fetch").await;

        let provider = Arc::new(ScriptedProvider::new(|_, req| match stage_of(req) {
            "plan" => Ok(response_with_tokens(
                r#"{"outline":["A","B"],"gaps":[{"id":"g1","description":"Gap one","priority":1},{"id":"g2","description":"Gap two","priority":2}]}"#,
                100,
                40,
            )),
            "gather" => {
                let prompt = match req.messages.first() {
                    Some(lh_core::ModelMessage::User { text }) => text.as_str(),
                    _ => "",
                };
                if prompt.contains("[g1]") {
                    Ok(response_with_tokens(
                        r#"{"searches":[],"fetches":["https://shared.example/common?utm_source=s1"],"reads":[]}"#,
                        70,
                        20,
                    ))
                } else {
                    Ok(response_with_tokens(
                        r#"{"searches":[],"fetches":["https://www.shared.example/common/#top","https://shared.example/b"],"reads":[]}"#,
                        70,
                        20,
                    ))
                }
            }
            "reflect" => {
                let prompt = match req.messages.first() {
                    Some(lh_core::ModelMessage::User { text }) => text.as_str(),
                    _ => "",
                };
                let has_b = prompt.contains("shared.example/b");
                if has_b {
                    Ok(response_with_tokens(
                        r#"{"answered_gap_ids":["g1","g2"],"unanswerable":false,"reason":"both done","new_gaps":[],"gap_notes":{}}"#,
                        60,
                        20,
                    ))
                } else {
                    Ok(response_with_tokens(
                        r#"{"answered_gap_ids":["g1"],"unanswerable":false,"reason":"one left","new_gaps":[],"gap_notes":{}}"#,
                        60,
                        20,
                    ))
                }
            }
            "synthesize" => {
                let prompt = match req.messages.first() {
                    Some(lh_core::ModelMessage::User { text }) => text.clone(),
                    _ => String::new(),
                };
                let ids: Vec<String> = prompt
                    .split("=== ")
                    .skip(1)
                    .filter_map(|part| part.split_whitespace().next())
                    .map(str::to_owned)
                    .collect();
                let body = json!({
                    "summary": "Combined",
                    "sections": [{
                        "heading": "A",
                        "claims": [
                            {
                                "text": "Shared evidence was retained.",
                                "citations": [{ "passage_id": ids[0] }]
                            },
                            {
                                "text": "Second gap evidence was retained.",
                                "citations": [{ "passage_id": ids[1] }]
                            }
                        ]
                    }],
                    "limitations": []
                });
                Ok(response_with_tokens(&body.to_string(), 90, 40))
            }
            "verify" => Ok(response_with_tokens(
                r#"{"verdicts":[
                    {"claim_index":0,"verdict":"supported","rationale":"ok"},
                    {"claim_index":1,"verdict":"supported","rationale":"ok"}
                ]}"#,
                40,
                20,
            )),
            other => panic!("unexpected stage {other}"),
        }));

        let outcome = fixture
            .run_research(
                provider,
                ResearchLaunch {
                    resume: None,
                    question: Some("Check parallel parity".to_owned()),
                    depth: Some(ResearchDepth::Standard),
                    context_brief: None,
                    parent_session_id: None,
                    parallel: Some(parallel),
                    token_budget: Some(20_000),
                    search_tools: None,
                    fetch_tools: None,
                },
                Arc::new(AtomicBool::new(false)),
            )
            .await
            .unwrap();

        assert_eq!(outcome.stop_reason, StopReason::AnsweredGaps);
        assert_eq!(outcome.passages_retained, 2);
        assert_eq!(fetch.count_for("common"), 1);
        assert_eq!(fetch.count_for("/b"), 1);
        assert!(outcome.verification.all_supported());
    }
}

#[tokio::test]
async fn research_tool_runs_lists_and_reads_passages_offline_via_ordinary_tool_interface() {
    use lh_core::{
        Tool, ToolCall, ToolCallContext,
        testing::{
            research::ResearchTool,
            session_events::ToolProgress,
            store::SessionId,
            tools::{
                ApprovalGate, ExecutionOutcome, FailClosedReviewer, OutputRecorder,
                UnavailableAnswerer,
            },
        },
    };
    use std::sync::RwLock;

    let mut fixture = ResearchFixture::new().await;
    fixture.register_tool(Arc::new(StubFetchTool::new(
        "web_fetch",
        vec![(
            "https://tool.example/page",
            200,
            "Tool Page",
            "ResearchTool reuses the session ToolRegistry directly.",
        )],
    )));
    fixture.set_config("research.fetch_tools", "web_fetch").await;

    let retained_id = Arc::new(std::sync::Mutex::new(String::new()));
    let retained_id_clone = Arc::clone(&retained_id);
    let provider = Arc::new(ScriptedProvider::new(move |_, req| match stage_of(req) {
        "plan" => Ok(response_with_tokens(
            r#"{"outline":["Tool"],"gaps":[{"id":"g1","description":"Check tool reuse","priority":1}]}"#,
            80,
            30,
        )),
        "gather" => Ok(response_with_tokens(
            r#"{"searches":[],"fetches":["https://tool.example/page"],"reads":[]}"#,
            60,
            20,
        )),
        "reflect" => Ok(response_with_tokens(
            r#"{"answered_gap_ids":["g1"],"unanswerable":false,"reason":"done","new_gaps":[],"gap_notes":{}}"#,
            50,
            20,
        )),
        "synthesize" => {
            let prompt = match req.messages.first() {
                Some(lh_core::ModelMessage::User { text }) => text.clone(),
                _ => String::new(),
            };
            let passage_id = prompt
                .split("=== ")
                .nth(1)
                .and_then(|part| part.split_whitespace().next())
                .unwrap()
                .to_owned();
            *retained_id_clone.lock().unwrap() = passage_id.clone();
            let body = json!({
                "summary": "Tool reuse works",
                "sections": [{
                    "heading": "Tool",
                    "claims": [{
                        "text": "ResearchTool reuses the session ToolRegistry directly.",
                        "citations": [{ "passage_id": passage_id }]
                    }]
                }],
                "limitations": []
            });
            Ok(response_with_tokens(&body.to_string(), 70, 30))
        }
        "verify" => Ok(response_with_tokens(
            r#"{"verdicts":[{"claim_index":0,"verdict":"supported","rationale":"exact"}]}"#,
            30,
            10,
        )),
        other => panic!("unexpected stage {other}"),
    }));

    let research_tool = ResearchTool::new(
        fixture.root.clone(),
        SessionId::new("parent-session").unwrap(),
        provider,
        Arc::new(RwLock::new("test/model".to_owned())),
        0.0,
        None,
        fixture.configuration.clone(),
        Arc::new(fixture.tools.clone()),
        Arc::clone(&fixture.events) as Arc<dyn lh_core::EventSink>,
        None,
    );

    let gate = ApprovalGate::new(
        &fixture.root,
        &fixture.session_db,
        fixture.project_grants.clone(),
    )
    .with_reviewer(Arc::new(FailClosedReviewer))
    .with_answerer(Arc::new(UnavailableAnswerer))
    .with_configuration(fixture.configuration.clone());
    let output = OutputRecorder::new(&fixture.session_db);
    let ctx = ToolCallContext {
        call_entry: fixture.call_entry,
        now: super::harness::now_ts(),
        interrupt: Arc::new(AtomicBool::new(false)),
        approval: gate.approver(),
        output: &output,
        progress: ToolProgress::new(
            Arc::clone(&fixture.events) as Arc<dyn lh_core::EventSink>,
            "call-1".to_owned(),
        ),
    };

    let run_result = research_tool
        .execute(
            &ToolCall {
                call_id: "c1".to_owned(),
                tool_name: "research".to_owned(),
                arguments: json!({
                    "question": "Does ResearchTool reuse ToolRegistry?",
                    "depth": "quick",
                    "context": "Parent session context"
                })
                .to_string(),
            },
            &ctx,
        )
        .await;
    assert_eq!(run_result.execution_outcome, ExecutionOutcome::Completed);
    let report = run_result.bounded_output.unwrap();
    assert!(report.contains("ResearchTool reuses the session ToolRegistry directly."));

    let list_result = research_tool
        .execute(
            &ToolCall {
                call_id: "c2".to_owned(),
                tool_name: "research".to_owned(),
                arguments: json!({ "action": "list" }).to_string(),
            },
            &ctx,
        )
        .await;
    assert_eq!(list_result.execution_outcome, ExecutionOutcome::Completed);
    let listed = list_result.bounded_output.unwrap();
    let run_id = listed
        .split_whitespace()
        .nth(1)
        .unwrap()
        .to_owned();

    let passage_id = retained_id.lock().unwrap().clone();
    let read_result = research_tool
        .execute(
            &ToolCall {
                call_id: "c3".to_owned(),
                tool_name: "research".to_owned(),
                arguments: json!({
                    "action": "read_passage",
                    "run_id": run_id,
                    "passage_id": passage_id
                })
                .to_string(),
            },
            &ctx,
        )
        .await;
    assert_eq!(read_result.execution_outcome, ExecutionOutcome::Completed);
    assert!(
        read_result
            .bounded_output
            .unwrap()
            .contains("ResearchTool reuses the session ToolRegistry directly.")
    );
}
