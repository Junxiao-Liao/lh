use lh_core::Tool;

use super::common::{Fixture, ScriptedProvider, call, permissive};
use lh_core::testing::tools::{EffectOutcome, ExecutionOutcome, edit::hashline::tag};

async fn read_hashline(fixture: &Fixture, path: &str, limit: Option<u64>) -> String {
    let (reviewer, answerer) = permissive();
    let gate = fixture.gate(reviewer, answerer);
    let read = fixture.read_tool();
    let mut arguments = serde_json::json!({"path": path});
    if let Some(limit) = limit {
        arguments["limit"] = serde_json::json!(limit);
    }
    let request = call("read", arguments);
    let context = fixture.context(&gate, &request).await;
    let result = read.execute(&request, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Completed);
    result.bounded_output.unwrap()
}

#[tokio::test]
async fn a_tagged_read_feeds_a_put_cut_patch() {
    let mut fixture = Fixture::new("hashline-apply").await;
    fixture.set_mode("hashline").await;
    fixture.write_file("a.txt", "one\ntwo\nthree\nfour\n");
    let body = read_hashline(&fixture, "a.txt", None).await;
    let value = tag("one\ntwo\nthree\nfour\n");
    assert!(body.starts_with(&format!("[a.txt#{value}]\n")));
    assert!(body.contains("1:one\n"));
    assert!(body.contains("4:four\n"));

    let (reviewer, answerer) = permissive();
    let gate = fixture.gate(reviewer, answerer);
    let edit = fixture.edit_tool(ScriptedProvider::new(vec![]));
    let input = format!(
        "*** Begin Patch\n[a.txt#{value}]\nPUT 2.=3:\n+TWO\n+THREE\nCUT 4\n*** End Patch\n"
    );
    let request = call("edit", serde_json::json!({"input": input}));
    let context = fixture.context(&gate, &request).await;
    let result = edit.execute(&request, &context).await;
    assert_eq!(result.effect_outcome, EffectOutcome::Committed);
    assert_eq!(result.edit_mode.as_deref(), Some("hashline"));
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("a.txt")).unwrap(),
        "one\nTWO\nTHREE\n"
    );
    let head = fixture.snapshots.head(&fixture.root.join("a.txt")).unwrap();
    assert_eq!(head.tag, tag("one\nTWO\nTHREE\n"));
}

#[tokio::test]
async fn a_stale_tag_is_rejected_with_both_tags_named() {
    let mut fixture = Fixture::new("hashline-stale").await;
    fixture.set_mode("hashline").await;
    fixture.write_file("a.txt", "one\ntwo\n");
    let body = read_hashline(&fixture, "a.txt", None).await;
    let old = tag("one\ntwo\n");
    assert!(body.contains(&format!("#{old}")));
    fixture.write_file("a.txt", "one\nchanged\n");
    let (reviewer, answerer) = permissive();
    let gate = fixture.gate(reviewer, answerer);
    let edit = fixture.edit_tool(ScriptedProvider::new(vec![]));
    let input = format!("*** Begin Patch\n[a.txt#{old}]\nPUT 2:\n+x\n*** End Patch\n");
    let request = call("edit", serde_json::json!({"input": input}));
    let context = fixture.context(&gate, &request).await;
    let result = edit.execute(&request, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Rejected);
    let message = result.bounded_output.as_deref().unwrap();
    assert!(message.contains(&format!("#{old}")));
    assert!(message.contains(&format!("#{}", tag("one\nchanged\n"))));
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("a.txt")).unwrap(),
        "one\nchanged\n"
    );
}

#[tokio::test]
async fn an_unseen_anchor_is_revealed_and_the_retry_succeeds() {
    let mut fixture = Fixture::new("hashline-unseen").await;
    fixture.set_mode("hashline").await;
    fixture.write_file("a.txt", "one\ntwo\nthree\n");
    let body = read_hashline(&fixture, "a.txt", Some(1)).await;
    let value = tag("one\ntwo\nthree\n");
    assert!(body.contains("1:one"));
    assert!(!body.contains("2:two"));

    let (reviewer, answerer) = permissive();
    let gate = fixture.gate(reviewer, answerer);
    let edit = fixture.edit_tool(ScriptedProvider::new(vec![]));
    let input = format!("*** Begin Patch\n[a.txt#{value}]\nPUT 2:\n+TWO\n*** End Patch\n");
    let request = call("edit", serde_json::json!({"input": input}));
    let context = fixture.context(&gate, &request).await;
    let result = edit.execute(&request, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Rejected);
    let message = result.bounded_output.as_deref().unwrap();
    assert!(message.contains("was not shown by a read"));
    assert!(message.contains("2:two"));

    let context = fixture.context(&gate, &request).await;
    let result = edit.execute(&request, &context).await;
    assert_eq!(result.effect_outcome, EffectOutcome::Committed);
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("a.txt")).unwrap(),
        "one\nTWO\nthree\n"
    );
}

#[tokio::test]
async fn missing_tag_and_missing_snapshot_are_distinct_rejections() {
    let mut fixture = Fixture::new("hashline-guards").await;
    fixture.set_mode("hashline").await;
    fixture.write_file("a.txt", "one\n");
    fixture.write_file("other.txt", "one\n");
    read_hashline(&fixture, "a.txt", None).await;
    let (reviewer, answerer) = permissive();
    let gate = fixture.gate(reviewer, answerer);
    let edit = fixture.edit_tool(ScriptedProvider::new(vec![]));

    let untagged = call(
        "edit",
        serde_json::json!({"input": "*** Begin Patch\n[a.txt]\nPUT 1:\n+x\n*** End Patch\n"}),
    );
    let context = fixture.context(&gate, &untagged).await;
    let result = edit.execute(&untagged, &context).await;
    assert!(
        result
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("needs this file's current tag")
    );

    let unknown = call(
        "edit",
        serde_json::json!({"input": "*** Begin Patch\n[other.txt#AB12]\nPUT 1:\n+x\n*** End Patch\n"}),
    );
    let context = fixture.context(&gate, &unknown).await;
    let result = edit.execute(&unknown, &context).await;
    assert!(
        result
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("no retained snapshot")
    );
}

#[tokio::test]
async fn seen_lines_carry_through_unchanged_runs_but_not_shifts() {
    let mut fixture = Fixture::new("hashline-carry").await;
    fixture.set_mode("hashline").await;
    fixture.write_file("a.txt", "one\ntwo\nthree\n");
    read_hashline(&fixture, "a.txt", None).await;
    let value = tag("one\ntwo\nthree\n");
    let (reviewer, answerer) = permissive();
    let gate = fixture.gate(reviewer, answerer);
    let edit = fixture.edit_tool(ScriptedProvider::new(vec![]));

    let replace = call(
        "edit",
        serde_json::json!({"input": format!("*** Begin Patch\n[a.txt#{value}]\nPUT 2:\n+TWO\n*** End Patch\n")}),
    );
    let context = fixture.context(&gate, &replace).await;
    let result = edit.execute(&replace, &context).await;
    assert_eq!(result.effect_outcome, EffectOutcome::Committed);
    let new_tag = tag("one\nTWO\nthree\n");
    let after_replace = call(
        "edit",
        serde_json::json!({"input": format!("*** Begin Patch\n[a.txt#{new_tag}]\nPUT 3:\n+THREE\n*** End Patch\n")}),
    );
    let context = fixture.context(&gate, &after_replace).await;
    let result = edit.execute(&after_replace, &context).await;
    assert_eq!(
        result.effect_outcome,
        EffectOutcome::Committed,
        "{result:?}"
    );

    let shifted_tag = tag("one\nTWO\nTHREE\n");
    let bof = call(
        "edit",
        serde_json::json!({"input": format!("*** Begin Patch\n[a.txt#{shifted_tag}]\nPUT <1:\n+zero\n*** End Patch\n")}),
    );
    let context = fixture.context(&gate, &bof).await;
    let result = edit.execute(&bof, &context).await;
    assert_eq!(result.effect_outcome, EffectOutcome::Committed);
    let final_tag = tag("zero\none\nTWO\nTHREE\n");
    let carried_anchor = call(
        "edit",
        serde_json::json!({"input": format!("*** Begin Patch\n[a.txt#{final_tag}]\nPUT 2:\n+ONE\n*** End Patch\n")}),
    );
    let context = fixture.context(&gate, &carried_anchor).await;
    let result = edit.execute(&carried_anchor, &context).await;
    assert_eq!(
        result.effect_outcome,
        EffectOutcome::Committed,
        "{result:?}"
    );

    let unseen_new_line = call(
        "edit",
        serde_json::json!({"input": format!("*** Begin Patch\n[a.txt#{}]\nPUT 1:\n+x\n*** End Patch\n", tag("zero\nONE\nTWO\nTHREE\n"))}),
    );
    let context = fixture.context(&gate, &unseen_new_line).await;
    let result = edit.execute(&unseen_new_line, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Rejected);
    assert!(
        result
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("was not shown by a read")
    );
}
