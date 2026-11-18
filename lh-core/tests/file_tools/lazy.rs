use lh_core::Tool;

use super::common::{Fixture, ScriptedProvider, call, permissive, text_response};
use lh_core::testing::tools::{EffectOutcome, ExecutionOutcome};

async fn read_whole(fixture: &Fixture, path: &str) {
    let (reviewer, answerer) = permissive();
    let gate = fixture.gate(reviewer, answerer);
    let read = fixture.read_tool();
    let request = call("read", serde_json::json!({"path": path}));
    let context = fixture.context(&gate, &request).await;
    read.execute(&request, &context).await;
}

#[tokio::test]
async fn a_lazy_skeleton_merges_through_the_apply_model() {
    let mut fixture = Fixture::new("edit-lazy").await;
    fixture.set_mode("lazy").await;
    fixture.write_file("a.txt", "one\ntwo\nthree\n");
    read_whole(&fixture, "a.txt").await;
    let apply = ScriptedProvider::new(vec![text_response("one\nTWO\nthree\n")]);
    let (reviewer, answerer) = permissive();
    let gate = fixture.gate(reviewer, answerer);
    let edit = fixture.edit_tool(apply.clone());
    let skeleton = "one\nTWO\n// ... existing code ...\n";
    let request = call(
        "edit",
        serde_json::json!({"files": [{"path": "a.txt", "skeleton": skeleton}]}),
    );
    let context = fixture.context(&gate, &request).await;
    let result = edit.execute(&request, &context).await;
    assert_eq!(result.effect_outcome, EffectOutcome::Committed);
    assert_eq!(result.edit_mode.as_deref(), Some("lazy"));
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("a.txt")).unwrap(),
        "one\nTWO\nthree\n"
    );
    let requests = apply.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].model, "stub/apply");
    let lh_core::ModelMessage::User { text } = &requests[0].messages[0] else {
        panic!("expected a user message");
    };
    assert!(text.contains("one\ntwo\nthree\n"));
    assert!(text.contains(skeleton));
}

#[tokio::test]
async fn lazy_requires_a_full_read_and_reports_apply_failures() {
    let mut fixture = Fixture::new("edit-lazy-guard").await;
    fixture.set_mode("lazy").await;
    fixture.write_file("a.txt", "one\n");
    let (reviewer, answerer) = permissive();
    let gate = fixture.gate(reviewer, answerer);
    let edit = fixture.edit_tool(ScriptedProvider::new(vec![text_response("x")]));
    let request = call(
        "edit",
        serde_json::json!({"files": [{"path": "a.txt", "skeleton": "x"}]}),
    );
    let context = fixture.context(&gate, &request).await;
    let result = edit.execute(&request, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Rejected);
    assert!(
        result
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("not read in full")
    );

    read_whole(&fixture, "a.txt").await;
    let empty = fixture.edit_tool(ScriptedProvider::new(vec![text_response("   ")]));
    let context = fixture.context(&gate, &request).await;
    let result = empty.execute(&request, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Failed);
    assert!(
        result
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("no content")
    );

    let failing = fixture.edit_tool(ScriptedProvider::new(vec![]));
    let context = fixture.context(&gate, &request).await;
    let result = failing.execute(&request, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Failed);
    assert!(
        result
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("apply model call failed")
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("a.txt")).unwrap(),
        "one\n"
    );
}

#[tokio::test]
async fn a_fenced_apply_answer_is_unwrapped() {
    let mut fixture = Fixture::new("edit-lazy-fence").await;
    fixture.set_mode("lazy").await;
    fixture.write_file("a.txt", "old\n");
    read_whole(&fixture, "a.txt").await;
    let apply = ScriptedProvider::new(vec![text_response("```\nnew\n```")]);
    let (reviewer, answerer) = permissive();
    let gate = fixture.gate(reviewer, answerer);
    let edit = fixture.edit_tool(apply);
    let request = call(
        "edit",
        serde_json::json!({"files": [{"path": "a.txt", "skeleton": "new"}]}),
    );
    let context = fixture.context(&gate, &request).await;
    let result = edit.execute(&request, &context).await;
    assert_eq!(result.effect_outcome, EffectOutcome::Committed);
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("a.txt")).unwrap(),
        "new\n"
    );
}
