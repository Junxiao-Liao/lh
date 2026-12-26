use std::time::Duration;

use lh_core::api::session::{EntryPayload, decode_entry};
use lh_e2e::fixtures::{
    TestFixture, graph_signature, turn_boundaries, user_texts, wait_for_child_session_id,
    wait_for_new_session_id, wait_for_session_snapshot,
};
use lh_e2e::mock_llm::{GatedStreamingChatServer, MockChatServer};
use lh_e2e::pty::{
    status_line, submit_prompt, wait_for, wait_for_screen, write_command_once_input_settles,
};

use super::create_branching_conversation;

#[test]
fn fork_and_clone_copy_the_full_tree_and_preserve_the_source() {
    let fixture = TestFixture::new("fork-active-branch");
    let server = MockChatServer::start(vec!["ALPHA_REPLY", "BETA_REPLY", "GAMMA_REPLY"]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_tui(100, 30);
    wait_for(&mut pty, "Quick Start");
    create_branching_conversation(&mut pty);

    let source_id = fixture.only_session_id();
    let source_before = wait_for_session_snapshot(
        &fixture,
        &source_id,
        |s| user_texts(&s.all).len() == 3 && turn_boundaries(&s.all) == 3,
        "source branch",
    );
    std::fs::write(fixture.root.join("fork-watch.txt"), "before fork\n").unwrap();
    let before_ids = fixture.session_ids();
    write_command_once_input_settles(
        &mut pty,
        "/fork",
        |_| fixture.session_ids() != before_ids,
        "fork db",
    );
    let fork_id = wait_for_new_session_id(&fixture, &before_ids);
    let fork = wait_for_session_snapshot(
        &fixture,
        &fork_id,
        |s| user_texts(&s.all).len() == 3 && user_texts(&s.active).len() == 2,
        "fork copy",
    );
    assert_eq!(
        user_texts(&fork.active),
        vec!["FIRST_PROMPT".to_owned(), "GAMMA_PROMPT".to_owned()]
    );
    assert!(fork.metadata.parent.is_none() && fork.metadata.model == source_before.metadata.model);
    let source_after = wait_for_session_snapshot(
        &fixture,
        &source_id,
        |s| user_texts(&s.all).len() == 3,
        "source after fork",
    );
    assert_eq!(
        graph_signature(&source_after.all),
        graph_signature(&source_before.all)
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("fork-watch.txt")).unwrap(),
        "before fork\n"
    );

    let before_clone = fixture.session_ids();
    write_command_once_input_settles(
        &mut pty,
        "/clone",
        |_| fixture.session_ids() != before_clone,
        "clone db",
    );
    let clone_id = wait_for_new_session_id(&fixture, &before_clone);
    let clone = wait_for_session_snapshot(
        &fixture,
        &clone_id,
        |s| user_texts(&s.all).len() == 3,
        "clone copy",
    );
    assert_eq!(user_texts(&clone.all), user_texts(&fork.all));
    write_command_once_input_settles(
        &mut pty,
        "/resume",
        |s| s.matches(" messages").count() == 3,
        "resume lists 3",
    );
    pty.write("\x1b[B\r").unwrap();
    wait_for_screen(&mut pty, |s| !s.contains("lh › resume"), "select session");
}

#[test]
fn fork_preserves_compaction_boundaries_and_plan_entries_and_blocks_while_busy() {
    let fixture = TestFixture::new("fork-compaction-plan");
    let long_alpha = "ALPHA_LONG_REPLY alpha context alpha context alpha context alpha context alpha context alpha context alpha context alpha context";
    let server = MockChatServer::start(vec![
        long_alpha,
        "BETA_LONG_REPLY beta context beta context beta context",
        "COMPACTED_SUMMARY",
        "FOLLOWUP_AFTER_FORK_REPLY",
    ]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_tui(100, 30);
    wait_for(&mut pty, "Quick Start");
    submit_prompt(
        &mut pty,
        "COMPACT_ONE_LONG_PROMPT with enough words to exceed summary length substantially",
        "ALPHA_LONG_REPLY",
    );
    submit_prompt(&mut pty, "COMPACT_TWO_PROMPT", "BETA_LONG_REPLY");
    pty.write("/plan\r").unwrap();
    wait_for(&mut pty, "lh › plan");
    pty.write("aPLAN_KEEP\r").unwrap();
    wait_for_screen(
        &mut pty,
        |s| s.contains("PLAN_KEEP") && s.contains("0/1 done"),
        "plan saved",
    );
    pty.write("\x1b").unwrap();
    wait_for_screen(&mut pty, |s| !s.contains("lh › plan"), "plan closed");
    pty.write("/compact\r\r").unwrap();
    wait_for(&mut pty, "compacted · older messages summarized");
    let before_ids = fixture.session_ids();
    write_command_once_input_settles(
        &mut pty,
        "/fork",
        |_| fixture.session_ids() != before_ids,
        "fork db",
    );
    let fork_id = wait_for_new_session_id(&fixture, &before_ids);
    wait_for_session_snapshot(
        &fixture,
        &fork_id,
        |s| {
            s.active
                .iter()
                .any(|e| e.kind == lh_core::api::session::EntryKind::CompactionSummary)
        },
        "fork compaction",
    );
    wait_for(&mut pty, "you are now in the copy");
    submit_prompt(&mut pty, "FOLLOWUP_AFTER_FORK", "FOLLOWUP_AFTER_FORK_REPLY");
    let followup = &server.recorded_requests()[3];
    assert!(
        followup.contains("COMPACTED_SUMMARY")
            && followup.contains("PLAN_KEEP")
            && !followup.contains("COMPACT_ONE_LONG_PROMPT")
    );
    drop(pty);

    let busy = TestFixture::new("fork-busy");
    let (bs, release) =
        GatedStreamingChatServer::start("BUSY_HEAD", "BUSY_TAIL", "BUSY_FOLLOWUP".to_owned());
    busy.configured_mock_server(&bs.base_url());
    let mut bp = busy.spawn_tui(100, 24);
    wait_for(&mut bp, "Quick Start");
    bp.write("RUNNING_PROMPT\r").unwrap();
    wait_for_screen(
        &mut bp,
        |s| s.contains("BUSY_HEAD") && status_line(s).contains("running"),
        "busy stream",
    );
    let before = busy.session_ids();
    bp.write("/fork\r").unwrap();
    wait_for(&mut bp, "enter again stops the running turn");
    assert_eq!(busy.session_ids(), before);
    release.send(()).unwrap();
    wait_for_screen(
        &mut bp,
        |s| s.contains("BUSY_TAIL") && !status_line(s).contains("running"),
        "busy complete",
    );
}

fn verify_clone_isolates_grants() {
    let fixture = TestFixture::new("clone-full-tree");
    let server = MockChatServer::start(vec![
        "ALPHA_REPLY",
        "BETA_REPLY",
        "GAMMA_REPLY",
        "CLONE_FOLLOWUP_REPLY",
        "SOURCE_FOLLOWUP_REPLY",
    ]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_tui(100, 30);
    wait_for(&mut pty, "Quick Start");
    create_branching_conversation(&mut pty);
    let source_id = fixture.only_session_id();
    let source_before = wait_for_session_snapshot(
        &fixture,
        &source_id,
        |s| user_texts(&s.all).len() == 3 && turn_boundaries(&s.all) == 3,
        "source before clone",
    );
    drop(pty);
    fixture.record_session_grant(&source_id);
    let mut pty = fixture.spawn_tui_with_args(&["resume", &source_id], &[], 100, 30);
    wait_for(&mut pty, "GAMMA_REPLY");
    assert_eq!(fixture.session_grant_count(&source_id), 1);
    let before_ids = fixture.session_ids();
    pty.write("/clone\r").unwrap();
    let clone_id = wait_for_new_session_id(&fixture, &before_ids);
    let clone = wait_for_session_snapshot(
        &fixture,
        &clone_id,
        |s| s.all.len() == source_before.all.len(),
        "clone",
    );
    assert_eq!(
        graph_signature(&clone.all),
        graph_signature(&source_before.all)
    );
    assert_eq!(
        (
            fixture.session_grant_count(&clone_id),
            fixture.session_grant_count(&source_id)
        ),
        (0, 1)
    );
    wait_for(&mut pty, "you are now in the copy");
    wait_for_screen(
        &mut pty,
        |screen| {
            let header = screen.lines().next().unwrap_or_default();
            header.contains("copy: ")
        },
        "the header names the copy",
    );
    pty.write("/resume\r").unwrap();
    let list = wait_for_screen(
        &mut pty,
        |screen| screen.matches(" messages").count() == 2,
        "both sessions",
    );
    assert_eq!(list.matches("copy: ").count(), 1, "{list}");
    pty.write("\x1b").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("lh › resume"),
        "the list of sessions is closed",
    );
    submit_prompt(&mut pty, "CLONE_FOLLOWUP", "CLONE_FOLLOWUP_REPLY");
    assert!(
        fixture
            .run_exec(&["--json", "--session", &source_id, "SOURCE_FOLLOWUP"])
            .status
            .success()
    );
    let source_final = wait_for_session_snapshot(
        &fixture,
        &source_id,
        |s| user_texts(&s.all).contains(&"SOURCE_FOLLOWUP".to_owned()),
        "source write",
    );
    let clone_final = wait_for_session_snapshot(
        &fixture,
        &clone_id,
        |s| user_texts(&s.all).contains(&"CLONE_FOLLOWUP".to_owned()),
        "clone write",
    );
    assert!(!user_texts(&source_final.all).contains(&"CLONE_FOLLOWUP".to_owned()));
    assert!(!user_texts(&clone_final.all).contains(&"SOURCE_FOLLOWUP".to_owned()));
}

fn verify_clone_empty_session() {
    let empty = TestFixture::new("clone-empty");
    let es = MockChatServer::start(vec!["EMPTY_CLONE_REPLY"]);
    empty.configured_mock_server(&es.base_url());
    let mut ep = empty.spawn_tui(100, 24);
    wait_for(&mut ep, "Quick Start");
    assert!(empty.session_ids().is_empty());
    ep.write("/clone\r").unwrap();
    wait_for(&mut ep, "you are now in the copy");
    ep.wait_for_condition(
        |_| empty.session_ids().len() == 2,
        "empty clone ids",
        Duration::from_secs(4),
    )
    .unwrap();
    let clone_id = empty
        .session_ids()
        .into_iter()
        .find(|id| id.matches('-').count() >= 2)
        .unwrap();
    submit_prompt(&mut ep, "EMPTY_CLONE_PROMPT", "EMPTY_CLONE_REPLY");
    wait_for_session_snapshot(
        &empty,
        &clone_id,
        |s| user_texts(&s.active) == vec!["EMPTY_CLONE_PROMPT".to_owned()],
        "empty clone writable",
    );
}

fn verify_clone_read_only_child_session() {
    let child_fx = TestFixture::new("clone-ro-child");
    let cs = MockChatServer::start(vec![
        "WARMUP_REPLY",
        "CHILD_REPLY",
        "COMPLETION_REPLY",
        "CLONED_CHILD_REPLY",
    ]);
    child_fx.configured_mock_server(&cs.base_url());
    let mut cp = child_fx.spawn_tui(100, 30);
    wait_for(&mut cp, "Quick Start");
    submit_prompt(&mut cp, "WARMUP_PROMPT", "WARMUP_REPLY");
    cp.write("/subtask\r").unwrap();
    wait_for(&mut cp, "lh › subtask");
    cp.write("\r").unwrap();
    wait_for(&mut cp, "lh › subtask › explore");
    cp.write("READ_ONLY_CHILD_TASK\r").unwrap();
    let child_id = wait_for_child_session_id(&child_fx);
    let child_before = wait_for_session_snapshot(
        &child_fx,
        &child_id,
        |s| {
            matches!(
                s.all.iter().map(decode_entry).collect::<Vec<_>>().as_slice(),
                [.., EntryPayload::AssistantMessage(reply), EntryPayload::TurnBoundary] if reply.contains("CHILD_REPLY")
            )
        },
        "finished child turn",
    );
    wait_for_screen(
        &mut cp,
        |s| s.contains("explore") && s.contains("completed") && !status_line(s).contains("running"),
        "child done",
    );
    cp.write("\x1b[B").unwrap();
    wait_for(&mut cp, "enter open");
    cp.write("\r").unwrap();
    wait_for_screen(
        &mut cp,
        |s| s.contains("[read-only]") && s.contains("CHILD_REPLY"),
        "child ro view",
    );
    let before = child_fx.session_ids();
    write_command_once_input_settles(
        &mut cp,
        "/clone",
        |_| child_fx.session_ids() != before,
        "clone child",
    );
    let clone_id = wait_for_new_session_id(&child_fx, &before);
    let clone = wait_for_session_snapshot(
        &child_fx,
        &clone_id,
        |s| s.all.len() == child_before.all.len(),
        "child clone",
    );
    assert!(clone.metadata.parent.is_none());
    wait_for_screen(&mut cp, |s| !s.contains("[read-only]"), "writable clone");
    write_command_once_input_settles(
        &mut cp,
        "CLONED_CHILD_PROMPT",
        |_| {
            child_fx
                .try_snapshot_session(&clone_id)
                .is_ok_and(|s| user_texts(&s.all).contains(&"CLONED_CHILD_PROMPT".to_owned()))
        },
        "write clone",
    );
}

#[test]
fn clone_isolates_grants_handles_empty_and_child_sessions() {
    verify_clone_isolates_grants();
    verify_clone_empty_session();
    verify_clone_read_only_child_session();
}
