use std::sync::Arc;

use lh_core::Tool;

use super::common::{Fixture, ScriptedAnswerer, ScriptedReviewer, allow_once, call};
use lh_core::{
    Answer, StoredGrantScope, Verdict,
    testing::tools::{EffectOutcome, ExecutionOutcome},
};

#[tokio::test]
async fn a_body_read_serves_the_range_revision_and_omission() {
    let fixture = Fixture::new("read-body").await;
    let content: String = (1..=3000).map(|n| format!("line {n}\n")).collect();
    fixture.write_file("big.txt", &content);
    let gate = fixture.gate(
        ScriptedReviewer::silent(),
        Arc::new(ScriptedAnswerer::new(vec![])),
    );
    let read = fixture.read_tool();

    let whole = call("read", serde_json::json!({"path": "big.txt", "limit": 5}));
    let context = fixture.context(&gate, &whole).await;
    let result = read.execute(&whole, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Completed);
    assert_eq!(result.effect_outcome, EffectOutcome::None);
    let served = result.served.as_ref().unwrap();
    assert_eq!(served.path, "big.txt");
    assert_eq!(served.first_line, 1);
    assert_eq!(served.last_line, 5);
    assert_eq!(served.total_lines, 3000);
    assert_eq!(
        served.revision,
        lh_core::testing::tools::files::revision(content.as_bytes())
    );
    assert_eq!(
        result.bounded_output.as_deref(),
        Some("line 1\nline 2\nline 3\nline 4\nline 5\n")
    );
    assert!(result.omission.is_none());
    assert!(result.output_file.is_none());

    let truncated = call("read", serde_json::json!({"path": "big.txt"}));
    let context = fixture.context(&gate, &truncated).await;
    let result = read.execute(&truncated, &context).await;
    let served = result.served.as_ref().unwrap();
    assert_eq!(served.last_line, 2000);
    let omission = result.omission.as_ref().unwrap();
    assert_eq!(omission.omitted_lines, 1000);
    let reference = result.output_file.as_ref().unwrap();
    let spooled = std::fs::read(fixture.root.join(&reference.path)).unwrap();
    assert_eq!(spooled, content.as_bytes());
    let rendered = lh_core::testing::tools::render_tool_result(&result);
    assert!(rendered.contains("Served lines 1-2000 of 3000."));
    assert!(rendered.contains("Use offset 2001 to continue."));

    let ranged = call(
        "read",
        serde_json::json!({"path": "big.txt", "offset": 2999, "limit": 10}),
    );
    let context = fixture.context(&gate, &ranged).await;
    let result = read.execute(&ranged, &context).await;
    let served = result.served.as_ref().unwrap();
    assert_eq!(
        (served.first_line, served.last_line, served.total_lines),
        (2999, 3000, 3000)
    );
    assert_eq!(
        result.bounded_output.as_deref(),
        Some("line 2999\nline 3000\n")
    );

    let beyond = call(
        "read",
        serde_json::json!({"path": "big.txt", "offset": 4000}),
    );
    let context = fixture.context(&gate, &beyond).await;
    let result = read.execute(&beyond, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Rejected);
    assert!(
        result
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("beyond the end")
    );
}

#[tokio::test]
async fn workspace_reads_run_without_a_reviewer_or_prompt() {
    let fixture = Fixture::new("read-silent").await;
    fixture.write_file("a.txt", "hello\n");
    let reviewer = ScriptedReviewer::silent();
    let answerer = Arc::new(ScriptedAnswerer::new(vec![]));
    let gate = fixture.gate(reviewer.clone(), answerer.clone());
    let read = fixture.read_tool();
    let request = call("read", serde_json::json!({"path": "a.txt"}));
    let context = fixture.context(&gate, &request).await;
    let result = read.execute(&request, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Completed);
    assert_eq!(result.bounded_output.as_deref(), Some("hello\n"));
    assert!(reviewer.requests.lock().unwrap().is_empty());
    assert!(answerer.prompts.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_outside_read_prompts_and_a_session_grant_covers_the_next_one() {
    let fixture = Fixture::new("read-outside").await;
    let outside = fixture.home.join("outside.txt");
    std::fs::write(&outside, "secret-free notes\n").unwrap();
    let reviewer = Arc::new(ScriptedReviewer::new(vec![Ok(Verdict::ask(
        "outside the workspace",
    ))]));
    let answerer = Arc::new(ScriptedAnswerer::new(vec![Ok(Answer::Forever(
        StoredGrantScope::Session,
    ))]));
    let gate = fixture.gate(reviewer.clone(), answerer.clone());
    let read = fixture.read_tool();
    let request = call(
        "read",
        serde_json::json!({"path": outside.display().to_string()}),
    );
    let context = fixture.context(&gate, &request).await;
    let result = read.execute(&request, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Completed);
    assert_eq!(
        result.bounded_output.as_deref(),
        Some("secret-free notes\n")
    );
    assert_eq!(reviewer.requests.lock().unwrap().len(), 1);
    assert_eq!(answerer.prompts.lock().unwrap().len(), 1);

    let again = call(
        "read",
        serde_json::json!({"path": outside.display().to_string()}),
    );
    let context = fixture.context(&gate, &again).await;
    let result = read.execute(&again, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Completed);
    assert_eq!(reviewer.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_denied_outside_read_returns_rejected_without_content() {
    let fixture = Fixture::new("read-denied").await;
    let outside = fixture.home.join("outside.txt");
    std::fs::write(&outside, "notes\n").unwrap();
    let (reviewer, _answerer) = allow_once();
    let answerer = Arc::new(ScriptedAnswerer::new(vec![Ok(Answer::Reject)]));
    let gate = fixture.gate(reviewer.clone(), answerer);
    let read = fixture.read_tool();
    let request = call(
        "read",
        serde_json::json!({"path": outside.display().to_string()}),
    );
    let context = fixture.context(&gate, &request).await;
    let result = read.execute(&request, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Rejected);
    assert!(!result.bounded_output.as_deref().unwrap().contains("notes"));
}

#[cfg(unix)]
#[tokio::test]
async fn a_symlink_out_of_the_workspace_still_prompts() {
    let fixture = Fixture::new("read-symlink").await;
    let outside = fixture.home.join("target.txt");
    std::fs::write(&outside, "outside\n").unwrap();
    std::os::unix::fs::symlink(&outside, fixture.root.join("link.txt")).unwrap();
    let reviewer = Arc::new(ScriptedReviewer::new(vec![Ok(Verdict::ask(
        "symlink escape",
    ))]));
    let answerer = Arc::new(ScriptedAnswerer::new(vec![Ok(Answer::Once)]));
    let gate = fixture.gate(reviewer.clone(), answerer);
    let read = fixture.read_tool();
    let request = call("read", serde_json::json!({"path": "link.txt"}));
    let context = fixture.context(&gate, &request).await;
    let result = read.execute(&request, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Completed);
    assert_eq!(reviewer.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn binary_and_empty_files_serve_records() {
    let fixture = Fixture::new("read-records").await;
    fixture.write_file("blob.bin", "abc");
    std::fs::write(fixture.root.join("blob.bin"), b"one\0two").unwrap();
    fixture.write_file("empty.txt", "");
    let gate = fixture.gate(
        ScriptedReviewer::silent(),
        Arc::new(ScriptedAnswerer::new(vec![])),
    );
    let read = fixture.read_tool();

    let request = call("read", serde_json::json!({"path": "blob.bin"}));
    let context = fixture.context(&gate, &request).await;
    let result = read.execute(&request, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Completed);
    assert!(result.served.is_none());
    assert!(
        result
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("binary or non-UTF-8")
    );

    let request = call("read", serde_json::json!({"path": "empty.txt"}));
    let context = fixture.context(&gate, &request).await;
    let result = read.execute(&request, &context).await;
    assert!(
        result
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("empty file")
    );
    assert_eq!(
        fixture.full_reads.revision(&fixture.root.join("empty.txt")),
        Some(lh_core::testing::tools::files::revision(b""))
    );
}

#[tokio::test]
async fn a_missing_file_or_directory_fails_with_a_reason() {
    let fixture = Fixture::new("read-missing").await;
    std::fs::create_dir(fixture.root.join("adir")).unwrap();
    let gate = fixture.gate(
        ScriptedReviewer::silent(),
        Arc::new(ScriptedAnswerer::new(vec![])),
    );
    let read = fixture.read_tool();
    let request = call("read", serde_json::json!({"path": "absent.txt"}));
    let context = fixture.context(&gate, &request).await;
    let result = read.execute(&request, &context).await;
    assert_eq!(
        result.execution_outcome,
        lh_core::testing::tools::ExecutionOutcome::Failed
    );
    let request = call("read", serde_json::json!({"path": "adir"}));
    let context = fixture.context(&gate, &request).await;
    let result = read.execute(&request, &context).await;
    assert!(
        result
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("not a regular file")
    );
}
