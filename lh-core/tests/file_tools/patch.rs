use lh_core::Tool;

use super::common::{Fixture, ScriptedProvider, call, permissive};
use lh_core::testing::tools::{EffectOutcome, ExecutionOutcome};

#[tokio::test]
async fn a_unified_diff_applies_with_approximate_line_numbers() {
    let mut fixture = Fixture::new("edit-patch").await;
    fixture.set_mode("patch").await;
    fixture.write_file("a.txt", "one\ntwo\nthree\n");
    let (reviewer, answerer) = permissive();
    let gate = fixture.gate(reviewer, answerer);
    let edit = fixture.edit_tool(ScriptedProvider::new(vec![]));
    let diff = "--- a/a.txt\n+++ b/a.txt\n@@ -99,3 +99,3 @@\n one\n-two\n+TWO\n three\n";
    let request = call("edit", serde_json::json!({"diff": diff}));
    let context = fixture.context(&gate, &request).await;
    let result = edit.execute(&request, &context).await;
    assert_eq!(result.effect_outcome, EffectOutcome::Committed);
    assert_eq!(result.edit_mode.as_deref(), Some("patch"));
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("a.txt")).unwrap(),
        "one\nTWO\nthree\n"
    );
}

#[tokio::test]
async fn patch_creates_and_deletes_files() {
    let mut fixture = Fixture::new("edit-patch-create").await;
    fixture.set_mode("patch").await;
    fixture.write_file("gone.txt", "bye\n");
    let (reviewer, answerer) = permissive();
    let gate = fixture.gate(reviewer, answerer);
    let edit = fixture.edit_tool(ScriptedProvider::new(vec![]));
    let diff = "--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1,2 @@\n+one\n+two\n\
                --- a/gone.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-bye\n";
    let request = call("edit", serde_json::json!({"diff": diff}));
    let context = fixture.context(&gate, &request).await;
    let result = edit.execute(&request, &context).await;
    assert_eq!(result.effect_outcome, EffectOutcome::Committed);
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("new.txt")).unwrap(),
        "one\ntwo\n"
    );
    assert!(!fixture.root.join("gone.txt").exists());
    let writes = result.files.as_ref().unwrap();
    assert_eq!(writes.len(), 2);
    assert!(writes.iter().all(|file| file.committed));
}

#[tokio::test]
async fn ambiguous_and_missing_context_are_refused() {
    let mut fixture = Fixture::new("edit-patch-bad").await;
    fixture.set_mode("patch").await;
    fixture.write_file("a.txt", "dup\ndup\n");
    let (reviewer, answerer) = permissive();
    let gate = fixture.gate(reviewer, answerer);
    let edit = fixture.edit_tool(ScriptedProvider::new(vec![]));

    let ambiguous = call(
        "edit",
        serde_json::json!({"diff": "--- a/a.txt\n+++ b/a.txt\n@@ -9 +9 @@\n-dup\n+x\n"}),
    );
    let context = fixture.context(&gate, &ambiguous).await;
    let result = edit.execute(&ambiguous, &context).await;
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
        serde_json::json!({"diff": "--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-absent\n+x\n"}),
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
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("a.txt")).unwrap(),
        "dup\ndup\n"
    );
}
