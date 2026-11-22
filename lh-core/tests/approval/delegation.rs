#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use lh_core::{
    bootstrap,
    testing::tools::{
        Action, AllowBasis, Answer, ApprovalMode, Decision, GrantColumns, GrantScope,
        MemoryWriteAction, PathReadAction, PathWriteAction, StoredGrantScope, SubagentSpawnAction,
        SubagentWriteAction, ToolPolicy, Verdict, WorkflowFanoutAction, WorkflowScriptAction,
    },
};

use super::fixtures::{Fixture, ScriptedAnswerer, ScriptedReviewer};

fn spawn(agent: &str, model: &str) -> Action {
    Action::SubagentSpawn(SubagentSpawnAction {
        agent: agent.into(),
        model: model.into(),
        task_label: "survey".into(),
    })
}

fn write_spawn(revision: &str) -> Action {
    Action::SubagentWrite(SubagentWriteAction {
        agent: "general".into(),
        task_label: "implement".into(),
        policy_revision: revision.into(),
    })
}

fn script(digest: &str) -> Action {
    Action::WorkflowScript(WorkflowScriptAction {
        name: "review".into(),
        digest: digest.into(),
        script: "return 1".into(),
        arguments: "{}".into(),
    })
}

fn fanout(count: u64) -> Action {
    Action::WorkflowFanout(WorkflowFanoutAction {
        name: "review".into(),
        child_count: count,
    })
}

#[tokio::test]
async fn read_only_denies_a_non_allowlisted_command_without_review_or_grant() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    stores
        .grants
        .record(
            &GrantColumns::command("make", "build", fixture.root.display().to_string()),
            lh_core::TimestampMs(1),
        )
        .await
        .unwrap();
    let reviewer = ScriptedReviewer::new(vec![]);
    let records = reviewer.records();
    let answerer = ScriptedAnswerer::new(vec![]);
    let prompts = answerer.prompts();
    let gate = fixture
        .gate(&stores)
        .with_policy(ToolPolicy::ReadOnly)
        .with_reviewer(Arc::new(reviewer))
        .with_answerer(Arc::new(answerer));

    let entry = fixture.call_entry(&stores.entries).await;
    let decision = gate
        .authorize(&fixture.command("make build"), entry, lh_core::TimestampMs(2))
        .await;

    assert!(matches!(decision, Decision::Denied { .. }));
    assert!(records.lock().unwrap().is_empty());
    assert!(prompts.lock().unwrap().is_empty());
    let decisions = stores.decisions.decisions().await.unwrap();
    assert_eq!(decisions[0].verdict, "policy_denied");
    assert_eq!(decisions[0].outcome, "denied");
}

#[tokio::test]
async fn read_only_allows_a_static_gate_command() {
    let fixture = Fixture::new();
    fixture.write("file.txt", "hello\n");
    let stores = fixture.stores().await;
    let gate = fixture.gate(&stores).with_policy(ToolPolicy::ReadOnly);

    let entry = fixture.call_entry(&stores.entries).await;
    let decision = gate
        .authorize(&fixture.command("cat file.txt"), entry, lh_core::TimestampMs(2))
        .await;

    assert_eq!(
        decision,
        Decision::Allowed {
            basis: AllowBasis::StaticGate
        }
    );
}

#[tokio::test]
async fn read_only_denies_writes_memory_and_delegation_even_in_yolo() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let gate = fixture
        .configured_gate(&stores, ApprovalMode::Yolo)
        .await
        .with_policy(ToolPolicy::ReadOnly);
    let actions = [
        Action::PathWrite(PathWriteAction {
            path: fixture.root.join("file.txt"),
            location: lh_core::ExecutionLocation::Host,
        }),
        Action::MemoryWrite(MemoryWriteAction {
            path: fixture.root.join(".agents/memory/entries/a.md"),
            entry_text: "entry".into(),
        }),
        spawn("explore", "stub/model"),
        write_spawn("1"),
        script("digest"),
        fanout(11),
    ];
    for action in actions {
        let entry = fixture.call_entry(&stores.entries).await;
        let decision = gate.authorize(&action, entry, lh_core::TimestampMs(2)).await;
        assert!(matches!(decision, Decision::Denied { .. }), "{action:?}");
    }
    let decisions = stores.decisions.decisions().await.unwrap();
    assert!(decisions.iter().all(|d| d.verdict == "policy_denied"));
}

#[tokio::test]
async fn read_only_reads_keep_the_ordinary_path() {
    let fixture = Fixture::new();
    fixture.write("file.txt", "hello\n");
    let stores = fixture.stores().await;
    let gate = fixture.gate(&stores).with_policy(ToolPolicy::ReadOnly);

    let entry = fixture.call_entry(&stores.entries).await;
    let decision = gate
        .authorize(
            &Action::PathRead(PathReadAction {
                path: fixture.root.join("file.txt"),
                location: lh_core::ExecutionLocation::Host,
            }),
            entry,
            lh_core::TimestampMs(2),
        )
        .await;

    assert_eq!(
        decision,
        Decision::Allowed {
            basis: AllowBasis::StaticGate
        }
    );
}

#[tokio::test]
async fn a_spawn_model_grant_round_trips_and_reuses() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let answerer = ScriptedAnswerer::new(vec![Ok(Answer::Forever(StoredGrantScope::Project))]);
    let prompts = answerer.prompts();
    let gate = fixture
        .configured_gate(&stores, ApprovalMode::Manual)
        .await
        .with_reviewer(Arc::new(ScriptedReviewer::new(vec![Ok(Verdict::allow("fine"))])))
        .with_answerer(Arc::new(answerer));

    let entry = fixture.call_entry(&stores.entries).await;
    let decision = gate
        .authorize(&spawn("explore", "stub/model"), entry, lh_core::TimestampMs(2))
        .await;
    assert!(matches!(
        decision,
        Decision::Allowed {
            basis: AllowBasis::UserGrant {
                scope: GrantScope::Project,
                ..
            }
        }
    ), "{decision:?}");
    let project_grants = bootstrap::open_project_grants(fixture.project_database())
        .grants()
        .await
        .unwrap();
    assert_eq!(project_grants.len(), 1);
    assert_eq!(project_grants[0].columns.kind, lh_core::GrantKind::SubagentModel);

    let gate = fixture
        .configured_gate(&stores, ApprovalMode::Auto)
        .await;
    let entry = fixture.call_entry(&stores.entries).await;
    let decision = gate
        .authorize(&spawn("explore", "stub/model"), entry, lh_core::TimestampMs(3))
        .await;
    assert!(matches!(
        decision,
        Decision::Allowed {
            basis: AllowBasis::StoredGrant(StoredGrantScope::Project)
        }
    ), "{decision:?}");
    assert_eq!(prompts.lock().unwrap().len(), 1);

    let answerer = ScriptedAnswerer::new(vec![Ok(Answer::Once)]);
    let prompts = answerer.prompts();
    let gate = fixture
        .configured_gate(&stores, ApprovalMode::Manual)
        .await
        .with_reviewer(Arc::new(ScriptedReviewer::new(vec![Ok(Verdict::allow("fine"))])))
        .with_answerer(Arc::new(answerer));
    let entry = fixture.call_entry(&stores.entries).await;
    let decision = gate
        .authorize(&spawn("explore", "other/model"), entry, lh_core::TimestampMs(4))
        .await;
    assert!(matches!(decision, Decision::Allowed { .. }), "{decision:?}");
    assert_eq!(prompts.lock().unwrap().len(), 1, "a different model re-prompts");
}

#[tokio::test]
async fn a_write_grant_invalidates_on_policy_change() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let answerer = ScriptedAnswerer::new(vec![Ok(Answer::Forever(StoredGrantScope::Project))]);
    let gate = fixture
        .configured_gate(&stores, ApprovalMode::Manual)
        .await
        .with_reviewer(Arc::new(ScriptedReviewer::new(vec![Ok(Verdict::allow("fine"))])))
        .with_answerer(Arc::new(answerer));

    let entry = fixture.call_entry(&stores.entries).await;
    let decision = gate
        .authorize(&write_spawn("1"), entry, lh_core::TimestampMs(2))
        .await;
    assert!(matches!(decision, Decision::Allowed { .. }), "{decision:?}");

    let gate = fixture
        .configured_gate(&stores, ApprovalMode::Auto)
        .await;
    let entry = fixture.call_entry(&stores.entries).await;
    let decision = gate
        .authorize(&write_spawn("1"), entry, lh_core::TimestampMs(3))
        .await;
    assert!(matches!(
        decision,
        Decision::Allowed {
            basis: AllowBasis::StoredGrant(StoredGrantScope::Project)
        }
    ), "{decision:?}");

    let answerer = ScriptedAnswerer::new(vec![Ok(Answer::Once)]);
    let prompts = answerer.prompts();
    let gate = fixture
        .configured_gate(&stores, ApprovalMode::Manual)
        .await
        .with_reviewer(Arc::new(ScriptedReviewer::new(vec![Ok(Verdict::allow("fine"))])))
        .with_answerer(Arc::new(answerer));
    let entry = fixture.call_entry(&stores.entries).await;
    let decision = gate
        .authorize(&write_spawn("2"), entry, lh_core::TimestampMs(4))
        .await;
    assert!(matches!(decision, Decision::Allowed { .. }), "{decision:?}");
    assert_eq!(prompts.lock().unwrap().len(), 1, "a policy change re-prompts");
}

#[tokio::test]
async fn a_workflow_script_grant_is_digest_keyed() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let answerer = ScriptedAnswerer::new(vec![Ok(Answer::Forever(StoredGrantScope::Session))]);
    let gate = fixture
        .configured_gate(&stores, ApprovalMode::Manual)
        .await
        .with_reviewer(Arc::new(ScriptedReviewer::new(vec![Ok(Verdict::allow("fine"))])))
        .with_answerer(Arc::new(answerer));

    let entry = fixture.call_entry(&stores.entries).await;
    let decision = gate
        .authorize(&script("digest-1"), entry, lh_core::TimestampMs(2))
        .await;
    assert!(matches!(decision, Decision::Allowed { .. }), "{decision:?}");
    let session_grants = stores.grants.grants().await.unwrap();
    assert_eq!(session_grants.len(), 1);
    assert_eq!(session_grants[0].columns.kind, lh_core::GrantKind::WorkflowScript);

    let gate = fixture
        .configured_gate(&stores, ApprovalMode::Auto)
        .await;
    let entry = fixture.call_entry(&stores.entries).await;
    let decision = gate
        .authorize(&script("digest-1"), entry, lh_core::TimestampMs(3))
        .await;
    assert!(matches!(
        decision,
        Decision::Allowed {
            basis: AllowBasis::StoredGrant(StoredGrantScope::Session)
        }
    ), "{decision:?}");

    let answerer = ScriptedAnswerer::new(vec![Ok(Answer::Once)]);
    let prompts = answerer.prompts();
    let gate = fixture
        .configured_gate(&stores, ApprovalMode::Manual)
        .await
        .with_reviewer(Arc::new(ScriptedReviewer::new(vec![Ok(Verdict::allow("fine"))])))
        .with_answerer(Arc::new(answerer));
    let entry = fixture.call_entry(&stores.entries).await;
    let decision = gate
        .authorize(&script("digest-2"), entry, lh_core::TimestampMs(4))
        .await;
    assert!(matches!(decision, Decision::Allowed { .. }), "{decision:?}");
    assert_eq!(prompts.lock().unwrap().len(), 1, "an edited script re-prompts");
}

#[tokio::test]
async fn fanout_offers_once_and_project_and_reuses() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let answerer = ScriptedAnswerer::new(vec![Ok(Answer::Forever(StoredGrantScope::Project))]);
    let prompts = answerer.prompts();
    let gate = fixture
        .configured_gate(&stores, ApprovalMode::Manual)
        .await
        .with_reviewer(Arc::new(ScriptedReviewer::new(vec![Ok(Verdict::allow("fine"))])))
        .with_answerer(Arc::new(answerer));

    let entry = fixture.call_entry(&stores.entries).await;
    let decision = gate
        .authorize(&fanout(11), entry, lh_core::TimestampMs(2))
        .await;
    assert!(matches!(decision, Decision::Allowed { .. }), "{decision:?}");
    assert_eq!(
        prompts.lock().unwrap()[0].scopes,
        vec![GrantScope::Once, GrantScope::Project]
    );

    let gate = fixture
        .configured_gate(&stores, ApprovalMode::Auto)
        .await;
    let entry = fixture.call_entry(&stores.entries).await;
    let decision = gate
        .authorize(&fanout(25), entry, lh_core::TimestampMs(3))
        .await;
    assert!(matches!(
        decision,
        Decision::Allowed {
            basis: AllowBasis::StoredGrant(StoredGrantScope::Project)
        }
    ), "{decision:?}");
    assert_eq!(prompts.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn manual_prompts_a_spawn_even_on_reviewer_allow() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let reviewer = ScriptedReviewer::new(vec![Ok(Verdict::allow("fine"))]);
    let answerer = ScriptedAnswerer::new(vec![Ok(Answer::Once)]);
    let prompts = answerer.prompts();
    let gate = fixture
        .configured_gate(&stores, ApprovalMode::Manual)
        .await
        .with_reviewer(Arc::new(reviewer))
        .with_answerer(Arc::new(answerer));

    let entry = fixture.call_entry(&stores.entries).await;
    let decision = gate
        .authorize(&spawn("explore", "stub/model"), entry, lh_core::TimestampMs(2))
        .await;
    assert!(matches!(
        decision,
        Decision::Allowed {
            basis: AllowBasis::UserGrant {
                scope: GrantScope::Once,
                ..
            }
        }
    ));
    assert_eq!(prompts.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn auto_runs_a_spawn_on_reviewer_allow_without_a_prompt() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let reviewer = ScriptedReviewer::new(vec![Ok(Verdict::allow("fine"))]);
    let answerer = ScriptedAnswerer::new(vec![]);
    let prompts = answerer.prompts();
    let gate = fixture
        .configured_gate(&stores, ApprovalMode::Auto)
        .await
        .with_reviewer(Arc::new(reviewer))
        .with_answerer(Arc::new(answerer));

    let entry = fixture.call_entry(&stores.entries).await;
    let decision = gate
        .authorize(&spawn("explore", "stub/model"), entry, lh_core::TimestampMs(2))
        .await;
    assert_eq!(
        decision,
        Decision::Allowed {
            basis: AllowBasis::ReviewerAllow
        }
    );
    assert!(prompts.lock().unwrap().is_empty());
}

#[tokio::test]
async fn yolo_runs_a_spawn_unreviewed() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let reviewer = ScriptedReviewer::new(vec![]);
    let records = reviewer.records();
    let gate = fixture
        .configured_gate(&stores, ApprovalMode::Yolo)
        .await
        .with_reviewer(Arc::new(reviewer));

    let entry = fixture.call_entry(&stores.entries).await;
    let decision = gate
        .authorize(&spawn("explore", "stub/model"), entry, lh_core::TimestampMs(2))
        .await;
    assert!(matches!(
        decision,
        Decision::Allowed {
            basis: AllowBasis::ModeAllow { .. }
        }
    ));
    assert!(records.lock().unwrap().is_empty());
    let decisions = stores.decisions.decisions().await.unwrap();
    assert_eq!(decisions[0].verdict, "mode_allow");
}