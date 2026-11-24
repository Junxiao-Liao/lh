use std::{
    fs,
    sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering}},
};

use serde_json::json;

use lh_core::{
    CitationVerdictKind, PassageId, ResearchDepth, ResearchLaunch, StopReason, bootstrap,
};

use super::harness::{
    ResearchFixture, ScriptedProvider, StubFetchTool, StubSearchTool, response_with_tokens,
    stage_of,
};

#[tokio::test]
async fn verification_distinguishes_missing_passage_from_unsupported_attribution_and_retrieves_offline() {
    let mut fixture = ResearchFixture::new().await;
    fixture.register_tool(Arc::new(StubSearchTool::ok(
        "web_search",
        json!([{"url": "https://lang.example/rust", "title": "Rust Notes", "snippet": "Notes"}]),
    )));
    fixture.register_tool(Arc::new(StubFetchTool::new(
        "web_fetch",
        vec![(
            "https://lang.example/rust",
            200,
            "Rust Notes",
            "Rust enforces memory safety at compile time through ownership and borrowing.",
        )],
    )));
    fixture.set_config("research.search_tools", "web_search").await;
    fixture.set_config("research.fetch_tools", "web_fetch").await;

    let retained_id = Arc::new(std::sync::Mutex::new(String::new()));
    let retained_id_clone = Arc::clone(&retained_id);
    let judge_calls = Arc::new(AtomicUsize::new(0));
    let judge_calls_clone = Arc::clone(&judge_calls);

    let provider = Arc::new(ScriptedProvider::new(move |_, req| match stage_of(req) {
        "plan" => Ok(response_with_tokens(
            r#"{"outline":["Safety"],"gaps":[{"id":"g1","description":"How does Rust ensure safety?","priority":1}]}"#,
            100,
            40,
        )),
        "gather" => Ok(response_with_tokens(
            r#"{"searches":[{"query":"Rust safety"}],"fetches":[],"reads":[]}"#,
            80,
            30,
        )),
        "reflect" => Ok(response_with_tokens(
            r#"{"answered_gap_ids":["g1"],"unanswerable":false,"reason":"done","new_gaps":[],"gap_notes":{}}"#,
            80,
            30,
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
                "summary": "Mixed claims for attribution check",
                "sections": [{
                    "heading": "Safety",
                    "claims": [
                        {
                            "text": "Rust enforces memory safety via ownership.",
                            "citations": [{ "passage_id": passage_id }]
                        },
                        {
                            "text": "Rust relies on a tracing garbage collector.",
                            "citations": [{ "passage_id": retained_id_clone.lock().unwrap().clone() }]
                        },
                        {
                            "text": "Claim pointing to a nonexistent passage.",
                            "citations": [{ "passage_id": "p-deadbeef" }]
                        }
                    ]
                }],
                "limitations": []
            });
            Ok(response_with_tokens(&body.to_string(), 120, 60))
        }
        "verify" => {
            let pass = judge_calls_clone.fetch_add(1, Ordering::SeqCst);
            if pass == 0 {
                Ok(response_with_tokens(
                    r#"{"verdicts":[
                        {"claim_index":0,"verdict":"supported","rationale":"ownership is stated"},
                        {"claim_index":1,"verdict":"unsupported_attribution","rationale":"passage does not mention GC"}
                    ]}"#,
                    80,
                    30,
                ))
            } else {
                Ok(response_with_tokens(
                    r#"{"verdicts":[
                        {"claim_index":0,"verdict":"supported","rationale":"ownership is stated"},
                        {"claim_index":1,"verdict":"unsupported_attribution","rationale":"still not supported"}
                    ]}"#,
                    80,
                    30,
                ))
            }
        }
        "repair" => {
            let pid = retained_id_clone.lock().unwrap().clone();
            let body = json!({
                "summary": "After repair pass",
                "sections": [{
                    "heading": "Safety",
                    "claims": [
                        {
                            "text": "Rust enforces memory safety via ownership.",
                            "citations": [{ "passage_id": pid }]
                        },
                        {
                            "text": "Rust relies on a tracing garbage collector.",
                            "citations": [{ "passage_id": retained_id_clone.lock().unwrap().clone() }]
                        },
                        {
                            "text": "Still pointing to a nonexistent passage.",
                            "citations": [{ "passage_id": "p-deadbeef" }]
                        }
                    ]
                }],
                "limitations": []
            });
            Ok(response_with_tokens(&body.to_string(), 100, 50))
        }
        other => panic!("unexpected stage {other}"),
    }));

    let outcome = fixture
        .run_research(
            provider,
            ResearchLaunch {
                resume: None,
                question: Some("How does Rust enforce safety?".to_owned()),
                depth: Some(ResearchDepth::Quick),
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

    assert_eq!(outcome.stop_reason, StopReason::AnsweredGaps);
    assert_eq!(outcome.verification.count(CitationVerdictKind::Supported), 1);
    assert_eq!(
        outcome
            .verification
            .count(CitationVerdictKind::UnsupportedAttribution),
        1
    );
    assert_eq!(
        outcome
            .verification
            .count(CitationVerdictKind::MissingPassage),
        1
    );
    assert!(outcome.report_markdown.contains("[UNVERIFIED: unsupported_attribution]"));
    assert!(outcome.report_markdown.contains("[UNVERIFIED: missing_passage]"));
    assert!(outcome.report_markdown.contains("attribution validity does not establish independent factual truth"));

    let pid_text = retained_id.lock().unwrap().clone();
    let pid = PassageId::new(&pid_text).unwrap();
    let offline = bootstrap::read_research_passage(&fixture.root, &outcome.run_id, &pid)
        .await
        .unwrap();
    assert!(offline.text.contains("memory safety at compile time"));
    assert_eq!(offline.record.canonical_locator, "https://lang.example/rust");
}

#[tokio::test]
async fn workspace_read_tool_retains_offline_passages_without_web_tools() {
    let fixture = ResearchFixture::new().await;
    fs::write(
        fixture.root.join("notes.txt"),
        "Line one: lh uses Turso.\nLine two: passages live offline.\n",
    )
    .unwrap();

    let provider = Arc::new(ScriptedProvider::new(|_, req| match stage_of(req) {
        "plan" => Ok(response_with_tokens(
            r#"{"outline":["Local"],"gaps":[{"id":"g1","description":"Read notes.txt","priority":1}]}"#,
            80,
            30,
        )),
        "gather" => Ok(response_with_tokens(
            r#"{"searches":[],"fetches":[],"reads":[{"path":"notes.txt"}]}"#,
            60,
            20,
        )),
        "reflect" => Ok(response_with_tokens(
            r#"{"answered_gap_ids":["g1"],"unanswerable":false,"reason":"read completed","new_gaps":[],"gap_notes":{}}"#,
            60,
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
            let body = json!({
                "summary": "Local notes summary",
                "sections": [{
                    "heading": "Local",
                    "claims": [{
                        "text": "lh uses Turso and stores passages offline.",
                        "citations": [{ "passage_id": passage_id, "quote": "lh uses Turso" }]
                    }]
                }],
                "limitations": []
            });
            Ok(response_with_tokens(&body.to_string(), 80, 40))
        }
        "verify" => Ok(response_with_tokens(
            r#"{"verdicts":[{"claim_index":0,"verdict":"supported","rationale":"verbatim in notes.txt"}]}"#,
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
                question: Some("What do local notes say?".to_owned()),
                depth: Some(ResearchDepth::Quick),
                context_brief: None,
                parent_session_id: None,
                parallel: Some(false),
                token_budget: None,
                search_tools: None,
                fetch_tools: None,
            },
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .unwrap();

    assert_eq!(outcome.passages_retained, 1);
    assert!(outcome.verification.all_supported());
    assert!(outcome.report_markdown.contains("file://notes.txt"));
}
