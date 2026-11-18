use lh_core::Tool;

use super::common::{Fixture, ScriptedProvider, call, permissive};
use lh_core::testing::tools::{EffectOutcome, ExecutionOutcome};

#[tokio::test]
async fn search_replace_blocks_apply_as_exact_replacements() {
    let mut fixture = Fixture::new("edit-blocks").await;
    fixture.set_mode("search_replace").await;
    fixture.write_file("a.txt", "alpha\nbeta\ngamma\n");
    let (reviewer, answerer) = permissive();
    let gate = fixture.gate(reviewer, answerer);
    let edit = fixture.edit_tool(ScriptedProvider::new(vec![]));
    let blocks = "<<<<<<< SEARCH\nbeta\n=======\nBETA\n>>>>>>> REPLACE\n\
                  <<<<<<< SEARCH\ngamma\n=======\n>>>>>>> REPLACE\n";
    let request = call(
        "edit",
        serde_json::json!({"files": [{"path": "a.txt", "blocks": blocks}]}),
    );
    let context = fixture.context(&gate, &request).await;
    let result = edit.execute(&request, &context).await;
    assert_eq!(result.effect_outcome, EffectOutcome::Committed);
    assert_eq!(result.edit_mode.as_deref(), Some("search_replace"));
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("a.txt")).unwrap(),
        "alpha\nBETA\n"
    );
}

#[tokio::test]
async fn malformed_blocks_and_ambiguous_searches_are_rejected() {
    let mut fixture = Fixture::new("edit-blocks-bad").await;
    fixture.set_mode("search_replace").await;
    fixture.write_file("a.txt", "dup\ndup\n");
    let (reviewer, answerer) = permissive();
    let gate = fixture.gate(reviewer, answerer);
    let edit = fixture.edit_tool(ScriptedProvider::new(vec![]));

    let malformed = call(
        "edit",
        serde_json::json!({"files": [{"path": "a.txt", "blocks": "<<<<<<< SEARCH\ndup\n>>>>>>> REPLACE\n"}]}),
    );
    let context = fixture.context(&gate, &malformed).await;
    let result = edit.execute(&malformed, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Rejected);
    assert!(
        result
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("SEARCH/REPLACE block")
    );

    let ambiguous = call(
        "edit",
        serde_json::json!({"files": [{"path": "a.txt", "blocks": "<<<<<<< SEARCH\ndup\n=======\nx\n>>>>>>> REPLACE\n"}]}),
    );
    let context = fixture.context(&gate, &ambiguous).await;
    let result = edit.execute(&ambiguous, &context).await;
    assert!(
        result
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("matches 2 places")
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("a.txt")).unwrap(),
        "dup\ndup\n"
    );
}
