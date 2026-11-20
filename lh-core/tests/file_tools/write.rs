use std::sync::Arc;

use lh_core::Tool;

use super::common::{Fixture, ScriptedAnswerer, ScriptedReviewer, call, permissive};
use lh_core::testing::tools::{EffectOutcome, ExecutionOutcome, files};

#[tokio::test]
async fn write_creates_a_file_through_approval_and_reports_the_diff() {
    let fixture = Fixture::new("write-create").await;
    let (reviewer, answerer) = permissive();
    let gate = fixture.gate(reviewer, answerer);
    let write = fixture.write_tool();
    let request = call(
        "write",
        serde_json::json!({"path": "new/dir/file.txt", "content": "hello\n"}),
    );
    let context = fixture.context(&gate, &request).await;
    let result = write.execute(&request, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Completed);
    assert_eq!(result.effect_outcome, EffectOutcome::Committed);
    assert_eq!(result.edit_mode.as_deref(), Some("write"));
    let writes = result.files.as_ref().unwrap();
    assert!(writes[0].committed);
    assert_eq!(writes[0].revision, files::revision(b"hello\n"));
    assert!(result.bounded_output.as_deref().unwrap().contains("+hello"));
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("new/dir/file.txt")).unwrap(),
        "hello\n"
    );
}

#[tokio::test]
async fn replacing_an_existing_file_requires_a_full_read_at_the_current_revision() {
    let fixture = Fixture::new("write-guard").await;
    fixture.write_file("a.txt", "old\n");
    let (reviewer, answerer) = permissive();
    let gate = fixture.gate(reviewer, answerer);
    let write = fixture.write_tool();
    let request = call(
        "write",
        serde_json::json!({"path": "a.txt", "content": "new\n"}),
    );
    let context = fixture.context(&gate, &request).await;
    let result = write.execute(&request, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Rejected);
    assert!(
        result
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("not read in full")
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("a.txt")).unwrap(),
        "old\n"
    );

    let read = fixture.read_tool();
    let read_request = call("read", serde_json::json!({"path": "a.txt"}));
    let context = fixture.context(&gate, &read_request).await;
    read.execute(&read_request, &context).await;

    let context = fixture.context(&gate, &request).await;
    let result = write.execute(&request, &context).await;
    assert_eq!(result.effect_outcome, EffectOutcome::Committed);
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("a.txt")).unwrap(),
        "new\n"
    );

    fixture.write_file("a.txt", "user edit\n");
    let context = fixture.context(&gate, &request).await;
    let result = write.execute(&request, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Rejected);
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("a.txt")).unwrap(),
        "user edit\n"
    );
}

#[tokio::test]
async fn write_refuses_binary_targets_and_denials_write_nothing() {
    let mut fixture = Fixture::new("write-refusals").await;
    std::fs::write(fixture.root.join("blob.bin"), b"one\0two").unwrap();
    let (reviewer, answerer) = permissive();
    let gate = fixture.gate(reviewer, answerer);
    let write = fixture.write_tool();
    let request = call(
        "write",
        serde_json::json!({"path": "blob.bin", "content": "x"}),
    );
    let context = fixture.context(&gate, &request).await;
    let result = write.execute(&request, &context).await;
    assert_eq!(
        result.execution_outcome,
        ExecutionOutcome::Rejected,
        "{}",
        result.bounded_output.clone().unwrap_or_default()
    );
    assert!(
        result
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("binary or non-UTF-8"),
        "{result:?}"
    );

    fixture.set_approval_mode("manual").await;
    let reviewer = Arc::new(ScriptedReviewer::new(vec![Ok(lh_core::Verdict::ask(
        "mutation",
    ))]));
    let answerer = Arc::new(ScriptedAnswerer::new(vec![Ok(lh_core::Answer::Reject)]));
    let gate = fixture.gate(reviewer, answerer);
    let request = call(
        "write",
        serde_json::json!({"path": "fresh.txt", "content": "x"}),
    );
    let context = fixture.context(&gate, &request).await;
    let result = write.execute(&request, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Rejected);
    assert!(!fixture.root.join("fresh.txt").exists());
}
