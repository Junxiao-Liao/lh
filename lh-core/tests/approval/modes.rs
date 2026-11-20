#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;

use lh_core::{
    testing::entry_tree::EntryOrdinal,
    testing::store::TimestampMs,
    testing::tools::{
        Action, AllowBasis, Answer, ApprovalGate, ApprovalMode, Decision, EgressAction,
        ExecutionLocation, GrantScope, MemoryWriteAction, PathReadAction, PathWriteAction,
        ReviewError, StoredGrantScope, Verdict, VerdictKind,
    },
};

use super::fixtures::{Fixture, ScriptedAnswerer, ScriptedReviewer, Stores};

async fn authorize(
    fixture: &Fixture,
    gate: &ApprovalGate,
    stores: &Stores,
    action: &Action,
) -> (Decision, EntryOrdinal) {
    let entry = fixture.call_entry(&stores.entries).await;
    let decision = gate.authorize(action, entry, TimestampMs(2)).await;
    (decision, entry)
}

#[cfg(feature = "sandbox")]
fn guest_command(fixture: &Fixture, command: &str) -> Action {
    Action::Command(lh_core::testing::tools::CommandAction {
        command: command.into(),
        working_directory: fixture.root.clone(),
        location: ExecutionLocation::Sandbox,
    })
}

fn guest_write(fixture: &Fixture, relative: &str) -> Action {
    Action::PathWrite(PathWriteAction {
        path: fixture.root.join(relative),
        location: ExecutionLocation::Sandbox,
    })
}

#[tokio::test]
async fn manual_prompts_a_reviewer_allowed_mutation_and_ignores_a_stored_grant() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let action = fixture.command("touch marker");

    let granting_gate = fixture
        .configured_gate(&stores, ApprovalMode::AllowEdits)
        .await;
    let reviewer = ScriptedReviewer::new(vec![Ok(Verdict::ask("needs a decision"))]);
    let answerer = ScriptedAnswerer::new(vec![Ok(Answer::Forever(StoredGrantScope::Session))]);
    let granting_gate = granting_gate
        .with_reviewer(Arc::new(reviewer))
        .with_answerer(Arc::new(answerer));
    let (granted, _) = authorize(&fixture, &granting_gate, &stores, &action).await;
    assert!(matches!(
        granted,
        Decision::Allowed {
            basis: AllowBasis::UserGrant { .. }
        }
    ));
    assert_eq!(stores.grants.grants().await.unwrap().len(), 1);

    let manual_gate = fixture.configured_gate(&stores, ApprovalMode::Manual).await;
    let reviewer = ScriptedReviewer::new(vec![Ok(Verdict::allow("safe"))]);
    let records = reviewer.records();
    let answerer = ScriptedAnswerer::new(vec![Ok(Answer::Once)]);
    let prompts = answerer.prompts();
    let manual_gate = manual_gate
        .with_reviewer(Arc::new(reviewer))
        .with_answerer(Arc::new(answerer));
    let (decision, _) = authorize(&fixture, &manual_gate, &stores, &action).await;

    assert_eq!(
        decision,
        Decision::Allowed {
            basis: AllowBasis::UserGrant {
                scope: GrantScope::Once,
                verdict: VerdictKind::Ask,
            }
        }
    );
    assert_eq!(records.lock().unwrap().len(), 1);
    {
        let prompts = prompts.lock().unwrap();
        assert_eq!(prompts.len(), 1);
        assert_eq!(prompts[0].verdict.kind(), VerdictKind::Ask);
    }
    assert_eq!(stores.grants.grants().await.unwrap().len(), 1);

    let allow_edits_gate = fixture.configured_gate(&stores, ApprovalMode::AllowEdits).await;
    let reviewer = ScriptedReviewer::new(vec![]);
    let records = reviewer.records();
    let allow_edits_gate = allow_edits_gate.with_reviewer(Arc::new(reviewer));
    let (again, _) = authorize(&fixture, &allow_edits_gate, &stores, &action).await;
    assert_eq!(
        again,
        Decision::Allowed {
            basis: AllowBasis::StoredGrant(StoredGrantScope::Session)
        }
    );
    assert!(records.lock().unwrap().is_empty());
}

#[tokio::test]
async fn allow_edits_runs_a_workspace_write_unreviewed() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let gate = fixture.configured_gate(&stores, ApprovalMode::AllowEdits).await;
    let reviewer = ScriptedReviewer::new(vec![]);
    let records = reviewer.records();
    let answerer = ScriptedAnswerer::new(vec![]);
    let prompts = answerer.prompts();
    let gate = gate
        .with_reviewer(Arc::new(reviewer))
        .with_answerer(Arc::new(answerer));

    let (decision, entry) =
        authorize(&fixture, &gate, &stores, &guest_write(&fixture, "file.txt")).await;

    assert_eq!(
        decision,
        Decision::Allowed {
            basis: AllowBasis::ModeAllow {
                mode: ApprovalMode::AllowEdits,
                reviewer: None,
            }
        }
    );
    assert!(records.lock().unwrap().is_empty());
    assert!(prompts.lock().unwrap().is_empty());
    let decisions = stores.decisions.decisions().await.unwrap();
    assert_eq!(decisions[0].call_entry, entry);
    assert_eq!(decisions[0].verdict, "mode_allow");
    assert_eq!(decisions[0].outcome, "allowed");
}

#[tokio::test]
async fn allow_edits_still_reviews_commands() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let gate = fixture.configured_gate(&stores, ApprovalMode::AllowEdits).await;
    let reviewer = ScriptedReviewer::new(vec![Ok(Verdict::ask("needs a decision"))]);
    let answerer = ScriptedAnswerer::new(vec![Ok(Answer::Once)]);
    let prompts = answerer.prompts();
    let gate = gate
        .with_reviewer(Arc::new(reviewer))
        .with_answerer(Arc::new(answerer));

    let (decision, _) =
        authorize(&fixture, &gate, &stores, &fixture.command("touch marker")).await;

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
async fn a_harness_state_write_prompts_with_once_and_session_only_in_every_mode() {
    for mode in [ApprovalMode::AllowEdits, ApprovalMode::Auto] {
        let fixture = Fixture::new();
        let stores = fixture.stores().await;
        let gate = fixture.configured_gate(&stores, mode).await;
        let reviewer = ScriptedReviewer::new(vec![Ok(Verdict::ask("harness state"))]);
        let answerer = ScriptedAnswerer::new(vec![Ok(Answer::Once)]);
        let prompts = answerer.prompts();
        let gate = gate
            .with_reviewer(Arc::new(reviewer))
            .with_answerer(Arc::new(answerer));

        let (decision, _) = authorize(
            &fixture,
            &gate,
            &stores,
            &guest_write(&fixture, ".agents/notes.md"),
        )
        .await;

        assert!(matches!(
            decision,
            Decision::Allowed {
                basis: AllowBasis::UserGrant { .. }
            }
        ));
        let prompts = prompts.lock().unwrap();
        assert_eq!(prompts.len(), 1);
        assert_eq!(prompts[0].scopes, vec![GrantScope::Once, GrantScope::Session]);
    }
}

#[tokio::test]
async fn auto_runs_a_reviewer_ask_mutation_without_a_prompt() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let gate = fixture.configured_gate(&stores, ApprovalMode::Auto).await;
    let reviewer = ScriptedReviewer::new(vec![Ok(Verdict::ask("probably fine"))]);
    let records = reviewer.records();
    let answerer = ScriptedAnswerer::new(vec![]);
    let prompts = answerer.prompts();
    let gate = gate
        .with_reviewer(Arc::new(reviewer))
        .with_answerer(Arc::new(answerer));

    let (decision, entry) =
        authorize(&fixture, &gate, &stores, &fixture.command("touch marker")).await;

    assert_eq!(
        decision,
        Decision::Allowed {
            basis: AllowBasis::ModeAllow {
                mode: ApprovalMode::Auto,
                reviewer: Some(VerdictKind::Ask),
            }
        }
    );
    assert_eq!(records.lock().unwrap().len(), 1);
    assert!(prompts.lock().unwrap().is_empty());
    let decisions = stores.decisions.decisions().await.unwrap();
    assert_eq!(decisions[0].call_entry, entry);
    assert_eq!(decisions[0].verdict, "mode_allow");
}

#[tokio::test]
async fn auto_keeps_the_reviewer_allow_basis_and_prompts_egress_ask() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let gate = fixture.configured_gate(&stores, ApprovalMode::Auto).await;
    let reviewer = ScriptedReviewer::new(vec![Ok(Verdict::allow("safe"))]);
    let gate = gate.with_reviewer(Arc::new(reviewer));
    let (allowed, _) =
        authorize(&fixture, &gate, &stores, &fixture.command("touch marker")).await;
    assert_eq!(
        allowed,
        Decision::Allowed {
            basis: AllowBasis::ReviewerAllow
        }
    );

    let gate = fixture.configured_gate(&stores, ApprovalMode::Auto).await;
    let reviewer = ScriptedReviewer::new(vec![Ok(Verdict::ask("new host"))]);
    let answerer = ScriptedAnswerer::new(vec![Ok(Answer::Once)]);
    let prompts = answerer.prompts();
    let gate = gate
        .with_reviewer(Arc::new(reviewer))
        .with_answerer(Arc::new(answerer));
    let egress = Action::Egress(EgressAction {
        host: "example.com".into(),
        location: ExecutionLocation::Sandbox,
    });
    let (decision, _) = authorize(&fixture, &gate, &stores, &egress).await;
    assert!(matches!(
        decision,
        Decision::Allowed {
            basis: AllowBasis::UserGrant { .. }
        }
    ));
    assert_eq!(prompts.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_memory_write_escalates_once_in_auto() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let gate = fixture.configured_gate(&stores, ApprovalMode::Auto).await;
    let reviewer = ScriptedReviewer::new(vec![Ok(Verdict::ask("review the entry"))]);
    let answerer = ScriptedAnswerer::new(vec![Ok(Answer::Once)]);
    let prompts = answerer.prompts();
    let gate = gate
        .with_reviewer(Arc::new(reviewer))
        .with_answerer(Arc::new(answerer));
    let action = Action::MemoryWrite(MemoryWriteAction {
        path: fixture.root.join(".agents/memory/entries/a.md"),
        entry_text: "entry text".into(),
    });

    let (decision, _) = authorize(&fixture, &gate, &stores, &action).await;

    assert!(matches!(
        decision,
        Decision::Allowed {
            basis: AllowBasis::UserGrant {
                scope: GrantScope::Once,
                ..
            }
        }
    ));
    let prompts = prompts.lock().unwrap();
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0].scopes, vec![GrantScope::Once]);
}

#[cfg(feature = "sandbox")]
#[tokio::test]
async fn more_auto_runs_guest_mutations_unreviewed_but_not_host_effects() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let gate = fixture.configured_gate(&stores, ApprovalMode::MoreAuto).await;
    let reviewer = ScriptedReviewer::new(vec![]);
    let records = reviewer.records();
    let answerer = ScriptedAnswerer::new(vec![]);
    let prompts = answerer.prompts();
    let gate = gate
        .with_reviewer(Arc::new(reviewer))
        .with_answerer(Arc::new(answerer));

    let (command, _) =
        authorize(&fixture, &gate, &stores, &guest_command(&fixture, "make build")).await;
    assert_eq!(
        command,
        Decision::Allowed {
            basis: AllowBasis::ModeAllow {
                mode: ApprovalMode::MoreAuto,
                reviewer: None,
            }
        }
    );
    let (write, _) =
        authorize(&fixture, &gate, &stores, &guest_write(&fixture, "file.txt")).await;
    assert!(matches!(
        write,
        Decision::Allowed {
            basis: AllowBasis::ModeAllow {
                mode: ApprovalMode::MoreAuto,
                ..
            }
        }
    ));
    assert!(records.lock().unwrap().is_empty());
    assert!(prompts.lock().unwrap().is_empty());

    let gate = fixture.configured_gate(&stores, ApprovalMode::MoreAuto).await;
    let reviewer = ScriptedReviewer::new(vec![Ok(Verdict::ask("host effect"))]);
    let answerer = ScriptedAnswerer::new(vec![Ok(Answer::Once)]);
    let prompts = answerer.prompts();
    let gate = gate
        .with_reviewer(Arc::new(reviewer))
        .with_answerer(Arc::new(answerer));
    let (host, _) =
        authorize(&fixture, &gate, &stores, &fixture.command("touch marker")).await;
    assert!(matches!(
        host,
        Decision::Allowed {
            basis: AllowBasis::UserGrant { .. }
        }
    ));
    assert_eq!(prompts.lock().unwrap().len(), 1);
}

#[cfg(not(feature = "sandbox"))]
#[tokio::test]
async fn a_stored_more_auto_resolves_to_auto_in_the_slim_release() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let gate = fixture.configured_gate(&stores, ApprovalMode::MoreAuto).await;
    let reviewer = ScriptedReviewer::new(vec![Ok(Verdict::ask("probably fine"))]);
    let answerer = ScriptedAnswerer::new(vec![]);
    let prompts = answerer.prompts();
    let gate = gate
        .with_reviewer(Arc::new(reviewer))
        .with_answerer(Arc::new(answerer));

    let (decision, _) =
        authorize(&fixture, &gate, &stores, &fixture.command("touch marker")).await;

    assert_eq!(
        decision,
        Decision::Allowed {
            basis: AllowBasis::ModeAllow {
                mode: ApprovalMode::Auto,
                reviewer: Some(VerdictKind::Ask),
            }
        }
    );
    assert!(prompts.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_failed_review_retries_with_backoff_then_recovers() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let gate = fixture
        .configured_gate(&stores, ApprovalMode::AllowEdits)
        .await;
    let reviewer = ScriptedReviewer::new(vec![
        Err(ReviewError::new("transient one")),
        Err(ReviewError::new("transient two")),
        Ok(Verdict::allow("safe after retries")),
    ]);
    let records = reviewer.records();
    let gate = gate.with_reviewer(Arc::new(reviewer));

    let (decision, _) =
        authorize(&fixture, &gate, &stores, &fixture.command("touch marker")).await;

    assert_eq!(
        decision,
        Decision::Allowed {
            basis: AllowBasis::ReviewerAllow
        }
    );
    assert_eq!(records.lock().unwrap().len(), 3);
}

#[tokio::test]
async fn an_exhausted_review_schedule_fails_closed_with_a_visible_notice() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let gate = fixture.gate(&stores);
    let reviewer = ScriptedReviewer::new(vec![Err(ReviewError::new("broken"))]);
    let records = reviewer.records();
    let gate = gate.with_reviewer(Arc::new(reviewer));

    let (decision, entry) =
        authorize(&fixture, &gate, &stores, &fixture.command("touch marker")).await;

    let Decision::Denied { reason } = decision else {
        panic!("expected a denial");
    };
    assert!(reason.contains("approval.reviewer.model"));
    assert_eq!(records.lock().unwrap().len(), 4);
    let decisions = stores.decisions.decisions().await.unwrap();
    assert_eq!(decisions[0].call_entry, entry);
    assert_eq!(decisions[0].verdict, "unavailable");
    assert_eq!(decisions[0].outcome, "denied");
}

#[tokio::test]
async fn yolo_runs_every_action_kind_unreviewed_in_both_locations() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let gate = fixture.configured_gate(&stores, ApprovalMode::Yolo).await;
    let reviewer = ScriptedReviewer::new(vec![]);
    let records = reviewer.records();
    let answerer = ScriptedAnswerer::new(vec![]);
    let prompts = answerer.prompts();
    let gate = gate
        .with_reviewer(Arc::new(reviewer))
        .with_answerer(Arc::new(answerer));

    let actions = [
        fixture.command("rm -rf /"),
        guest_write(&fixture, "file.txt"),
        guest_write(&fixture, ".agents/notes.md"),
        Action::MemoryWrite(MemoryWriteAction {
            path: fixture.root.join(".agents/memory/entries/a.md"),
            entry_text: "entry text".into(),
        }),
        Action::Egress(EgressAction {
            host: "example.com".into(),
            location: ExecutionLocation::Sandbox,
        }),
        Action::PathRead(PathReadAction {
            path: PathBuf::from("/etc/hosts"),
            location: ExecutionLocation::Host,
        }),
    ];
    for action in actions {
        let (decision, entry) = authorize(&fixture, &gate, &stores, &action).await;
        assert_eq!(
            decision,
            Decision::Allowed {
                basis: AllowBasis::ModeAllow {
                    mode: ApprovalMode::Yolo,
                    reviewer: None,
                }
            }
        );
        let decisions = stores.decisions.decisions().await.unwrap();
        let last = decisions.last().unwrap();
        assert_eq!(last.call_entry, entry);
        assert_eq!(last.verdict, "mode_allow");
        assert_eq!(last.outcome, "allowed");
    }
    assert!(records.lock().unwrap().is_empty());
    assert!(prompts.lock().unwrap().is_empty());
    assert!(gate.drain_notices().is_empty());
}

#[cfg(feature = "sandbox")]
#[tokio::test]
async fn yolo_runs_guest_commands_unreviewed() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let gate = fixture.configured_gate(&stores, ApprovalMode::Yolo).await;
    let reviewer = ScriptedReviewer::new(vec![]);
    let records = reviewer.records();
    let gate = gate.with_reviewer(Arc::new(reviewer));

    let (decision, _) =
        authorize(&fixture, &gate, &stores, &guest_command(&fixture, "make build")).await;
    assert_eq!(
        decision,
        Decision::Allowed {
            basis: AllowBasis::ModeAllow {
                mode: ApprovalMode::Yolo,
                reviewer: None,
            }
        }
    );
    assert!(records.lock().unwrap().is_empty());
}

async fn break_audit_store(stores: &Stores) {
    let raw = turso::Builder::new_local(stores.database.path().to_str().unwrap())
        .build()
        .await
        .unwrap()
        .connect()
        .unwrap();
    raw.execute("DROP TABLE approval_decision", ()).await.unwrap();
}

#[tokio::test]
async fn yolo_runs_when_the_audit_store_is_broken_and_notifies() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let gate = fixture.configured_gate(&stores, ApprovalMode::Yolo).await;
    break_audit_store(&stores).await;

    let (decision, _) =
        authorize(&fixture, &gate, &stores, &fixture.command("touch marker")).await;

    assert_eq!(
        decision,
        Decision::Allowed {
            basis: AllowBasis::ModeAllow {
                mode: ApprovalMode::Yolo,
                reviewer: None,
            }
        }
    );
    let notices = gate.drain_notices();
    assert_eq!(notices.len(), 1);
    assert!(notices[0].contains("yolo"));
    assert!(gate.drain_notices().is_empty());
}

#[tokio::test]
async fn a_broken_audit_store_still_fails_closed_in_a_reviewed_mode() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let gate = fixture.configured_gate(&stores, ApprovalMode::Auto).await;
    let reviewer = ScriptedReviewer::new(vec![Ok(Verdict::allow("safe"))]);
    let gate = gate.with_reviewer(Arc::new(reviewer));
    break_audit_store(&stores).await;

    let (decision, _) =
        authorize(&fixture, &gate, &stores, &fixture.command("touch marker")).await;

    assert!(matches!(decision, Decision::Denied { .. }));
    assert!(gate.drain_notices().is_empty());
}