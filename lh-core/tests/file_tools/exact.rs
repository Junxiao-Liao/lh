use std::sync::Arc;

use lh_core::Tool;

use super::common::{Fixture, ScriptedAnswerer, ScriptedReviewer, allow_once, call, permissive};
use lh_core::testing::tools::{EffectOutcome, ExecutionOutcome, files};

async fn read_whole(fixture: &Fixture, path: &str) {
    let gate = fixture.gate(
        ScriptedReviewer::silent(),
        Arc::new(ScriptedAnswerer::new(vec![])),
    );
    let read = fixture.read_tool();
    let request = call("read", serde_json::json!({"path": path}));
    let context = fixture.context(&gate, &request).await;
    let result = read.execute(&request, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Completed);
}

#[tokio::test]
async fn an_exact_edit_returns_the_diff_revision_and_commit() {
    let fixture = Fixture::new("edit-exact").await;
    fixture.write_file("a.txt", "one\ntwo\nthree\n");
    read_whole(&fixture, "a.txt").await;
    let (reviewer, answerer) = allow_once();
    let gate = fixture.gate(reviewer, answerer);
    let edit = fixture.edit_tool(super::common::ScriptedProvider::new(vec![]));
    let request = call(
        "edit",
        serde_json::json!({"files": [{"path": "a.txt", "edits": [
            {"old_text": "two", "new_text": "TWO"}
        ]}]}),
    );
    let context = fixture.context(&gate, &request).await;
    let result = edit.execute(&request, &context).await;
    assert_eq!(
        result.execution_outcome,
        ExecutionOutcome::Completed,
        "{}",
        result.bounded_output.clone().unwrap_or_default()
    );
    assert_eq!(result.effect_outcome, EffectOutcome::Committed);
    assert_eq!(result.edit_mode.as_deref(), Some("exact"));
    let writes = result.files.as_ref().unwrap();
    assert_eq!(writes.len(), 1);
    assert!(writes[0].committed);
    assert_eq!(writes[0].revision, files::revision(b"one\nTWO\nthree\n"));
    let diff = result.bounded_output.as_deref().unwrap();
    assert!(diff.contains("--- a.txt"));
    assert!(diff.contains("-two"));
    assert!(diff.contains("+TWO"));
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("a.txt")).unwrap(),
        "one\nTWO\nthree\n"
    );
}

#[tokio::test]
async fn duplicate_overlap_and_missing_targets_are_distinct_rejections() {
    let fixture = Fixture::new("edit-rejections").await;
    fixture.write_file("a.txt", "dup\ndup\nother\n");
    let (reviewer, answerer) = permissive();
    let gate = fixture.gate(reviewer, answerer);
    let edit = fixture.edit_tool(super::common::ScriptedProvider::new(vec![]));

    let duplicate = call(
        "edit",
        serde_json::json!({"files": [{"path": "a.txt", "edits": [{"old_text": "dup", "new_text": "x"}]}]}),
    );
    let context = fixture.context(&gate, &duplicate).await;
    let result = edit.execute(&duplicate, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Rejected);
    assert!(
        result
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("matches 2 places")
    );

    let missing = call(
        "edit",
        serde_json::json!({"files": [{"path": "a.txt", "edits": [{"old_text": "absent", "new_text": "x"}]}]}),
    );
    let context = fixture.context(&gate, &missing).await;
    let result = edit.execute(&missing, &context).await;
    assert!(
        result
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("was not found")
    );
    assert!(
        result
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("Fresh span")
    );

    fixture.write_file("b.txt", "abcdef\n");
    let overlap = call(
        "edit",
        serde_json::json!({"files": [{"path": "b.txt", "edits": [
            {"old_text": "abcd", "new_text": "x"},
            {"old_text": "cdef", "new_text": "y"}
        ]}]}),
    );
    let context = fixture.context(&gate, &overlap).await;
    let result = edit.execute(&overlap, &context).await;
    assert!(
        result
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("overlap")
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("a.txt")).unwrap(),
        "dup\ndup\nother\n"
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("b.txt")).unwrap(),
        "abcdef\n"
    );
}

#[tokio::test]
async fn crlf_and_bom_survive_an_edit() {
    let fixture = Fixture::new("edit-crlf").await;
    let original = "\u{FEFF}one\r\ntwo\r\n".as_bytes().to_vec();
    std::fs::write(fixture.root.join("crlf.txt"), &original).unwrap();
    read_whole(&fixture, "crlf.txt").await;
    let (reviewer, answerer) = permissive();
    let gate = fixture.gate(reviewer, answerer);
    let edit = fixture.edit_tool(super::common::ScriptedProvider::new(vec![]));
    let request = call(
        "edit",
        serde_json::json!({"files": [{"path": "crlf.txt", "edits": [
            {"old_text": "two", "new_text": "TWO"}
        ]}]}),
    );
    let context = fixture.context(&gate, &request).await;
    let result = edit.execute(&request, &context).await;
    assert_eq!(result.effect_outcome, EffectOutcome::Committed);
    assert_eq!(
        std::fs::read(fixture.root.join("crlf.txt")).unwrap(),
        "\u{FEFF}one\r\nTWO\r\n".as_bytes()
    );
}

#[tokio::test]
async fn a_partial_read_cannot_authorize_a_whole_file_replacement() {
    let fixture = Fixture::new("edit-partial-guard").await;
    let content: String = (1..=10).map(|n| format!("line {n}\n")).collect();
    fixture.write_file("a.txt", &content);
    let (reviewer, answerer) = permissive();
    let gate = fixture.gate(reviewer, answerer);
    let read = fixture.read_tool();
    let partial = call("read", serde_json::json!({"path": "a.txt", "limit": 3}));
    let context = fixture.context(&gate, &partial).await;
    read.execute(&partial, &context).await;

    let edit = fixture.edit_tool(super::common::ScriptedProvider::new(vec![]));
    let replacement = call(
        "edit",
        serde_json::json!({"files": [{"path": "a.txt", "edits": [
            {"old_text": content, "new_text": "replaced\n"}
        ]}]}),
    );
    let context = fixture.context(&gate, &replacement).await;
    let result = edit.execute(&replacement, &context).await;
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
        content
    );

    read_whole(&fixture, "a.txt").await;
    let context = fixture.context(&gate, &replacement).await;
    let result = edit.execute(&replacement, &context).await;
    assert_eq!(result.effect_outcome, EffectOutcome::Committed);
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("a.txt")).unwrap(),
        "replaced\n"
    );
}

#[tokio::test]
async fn a_changed_file_rejects_the_stale_edit_with_a_fresh_span() {
    let fixture = Fixture::new("edit-stale").await;
    fixture.write_file("a.txt", "before\n");
    read_whole(&fixture, "a.txt").await;
    fixture.write_file("a.txt", "after\n");
    let (reviewer, answerer) = permissive();
    let gate = fixture.gate(reviewer, answerer);
    let edit = fixture.edit_tool(super::common::ScriptedProvider::new(vec![]));
    let request = call(
        "edit",
        serde_json::json!({"files": [{"path": "a.txt", "edits": [{"old_text": "before", "new_text": "x"}]}]}),
    );
    let context = fixture.context(&gate, &request).await;
    let result = edit.execute(&request, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Rejected);
    let message = result.bounded_output.as_deref().unwrap();
    assert!(message.contains("was not found"));
    assert!(message.contains("after"));
}

#[tokio::test]
async fn a_multi_file_batch_reports_a_partial_commit() {
    let fixture = Fixture::new("edit-partial").await;
    fixture.write_file("a.txt", "one\n");
    fixture.write_file("b.txt", "two\n");
    read_whole(&fixture, "a.txt").await;
    read_whole(&fixture, "b.txt").await;
    let directory = fixture.root.join("blocked");
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(directory.join("child"), "x\ny\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o555)).unwrap();
        if std::fs::write(directory.join("probe"), "p").is_ok() {
            let _ = std::fs::remove_file(directory.join("probe"));
            std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o755)).unwrap();
            eprintln!("skipping partial-commit check: directory writes are not blocked");
            return;
        }
    }
    let (reviewer, answerer) = permissive();
    let gate = fixture.gate(reviewer, answerer);
    let edit = fixture.edit_tool(super::common::ScriptedProvider::new(vec![]));
    let request = call(
        "edit",
        serde_json::json!({"files": [
            {"path": "a.txt", "edits": [{"old_text": "one", "new_text": "ONE"}]},
            {"path": "blocked/child", "edits": [{"old_text": "x", "new_text": "X"}]}
        ]}),
    );
    let context = fixture.context(&gate, &request).await;
    let result = edit.execute(&request, &context).await;
    assert_eq!(
        result.execution_outcome,
        ExecutionOutcome::Failed,
        "{}",
        result.bounded_output.clone().unwrap_or_default()
    );
    assert_eq!(result.effect_outcome, EffectOutcome::Partial);
    let writes = result.files.as_ref().unwrap();
    assert!(writes[0].committed);
    assert!(!writes[1].committed);
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("a.txt")).unwrap(),
        "ONE\n"
    );
    assert_eq!(
        std::fs::read_to_string(directory.join("child")).unwrap(),
        "x\ny\n"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[tokio::test]
async fn a_denied_edit_writes_nothing() {
    let mut fixture = Fixture::new("edit-denied").await;
    fixture.set_approval_mode("manual").await;
    fixture.write_file("a.txt", "one\n");
    let reviewer = Arc::new(ScriptedReviewer::new(vec![Ok(lh_core::Verdict::ask(
        "mutation",
    ))]));
    let answerer = Arc::new(ScriptedAnswerer::new(vec![Ok(lh_core::Answer::Reject)]));
    let gate = fixture.gate(reviewer, answerer);
    let edit = fixture.edit_tool(super::common::ScriptedProvider::new(vec![]));
    let request = call(
        "edit",
        serde_json::json!({"files": [{"path": "a.txt", "edits": [{"old_text": "one", "new_text": "two"}]}]}),
    );
    let context = fixture.context(&gate, &request).await;
    let result = edit.execute(&request, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Rejected);
    assert_eq!(result.effect_outcome, EffectOutcome::None);
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("a.txt")).unwrap(),
        "one\n"
    );
}
