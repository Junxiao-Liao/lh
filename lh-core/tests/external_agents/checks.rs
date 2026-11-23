//! The 2.18 acceptance checks: backend union resolution, entry authority,
//! catalog switching, entry-keyed spawn approval, full turns over both
//! negotiated versions, permission routing, fail-closed transport loss,
//! reattach, the no-idle-process rule and a workflow external child.

use std::sync::{Arc, atomic::AtomicBool};

use lh_core::{
    Answer, ChildAccess, ExecutionOutcome, StoredGrantScope, TaskState, WriteScope,
    bootstrap,
    testing::agents::{ChildRuns, ChildSpawner, SubagentTool},
    testing::entry_tree::{EntryKind, EntryTree, entry_text},
    testing::provider::{ProviderSet, ToolCall},
    testing::store::TimestampMs,
    testing::session_events::ToolProgress,
    testing::tools::{OutputRecorder, Tool, ToolCallContext, UnavailableAnswerer, VerdictKind},
};
use serde_json::json;

use super::harness::{Fixture, FixedReviewer, ScriptedAnswerer, now, process_gone};

pub(crate) type Check = (
    &'static str,
    fn() -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>>>>,
);

pub(crate) const CHECKS: &[Check] = &[
    ("the backend resolves as a union", || Box::pin(the_backend_resolves_as_a_union())),
    ("entries resolve project over global", || Box::pin(entries_resolve_project_over_global())),
    ("the catalog switches and restores", || Box::pin(the_catalog_switches_and_restores())),
    ("a spawn prompts with the entry named", || Box::pin(a_spawn_prompts_with_the_entry_named())),
    ("a denied spawn starts nothing", || Box::pin(a_denied_spawn_starts_nothing())),
    ("a caller model override is refused", || Box::pin(a_caller_model_override_is_refused())),
    ("a full v2 turn returns the report", || Box::pin(a_full_v2_turn_returns_the_report())),
    ("a v1 agent negotiates the fallback", || Box::pin(a_v1_agent_negotiates_the_fallback())),
    ("a permission deny reaches the harness", || Box::pin(a_permission_deny_reaches_the_harness())),
    ("an unmatched option answers cancelled", || Box::pin(an_unmatched_option_answers_cancelled())),
    ("transport loss fails closed", || Box::pin(transport_loss_fails_closed())),
    ("an idle child holds no adapter process", || Box::pin(an_idle_child_holds_no_adapter_process())),
    ("background completion and reattach", || Box::pin(background_completion_and_reattach())),
    ("a v1 load replay stays out of the report", || Box::pin(a_v1_load_replay_stays_out_of_the_report())),
    ("continuation without reattach fails", || Box::pin(continuation_without_reattach_fails())),
    ("a workflow runs an external child", || Box::pin(a_workflow_runs_an_external_child())),
    ("yolo runs a harness permission unreviewed", || Box::pin(yolo_runs_a_harness_permission_unreviewed())),
    ("auto reviews a harness permission", || Box::pin(auto_reviews_a_harness_permission())),
    ("the entry digest keys the project grant", || Box::pin(the_entry_digest_keys_the_project_grant())),
];

fn expect(condition: bool, message: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.to_owned())
    }
}

async fn the_backend_resolves_as_a_union() -> Result<(), String> {
    let fixture = Fixture::new("union");
    let configuration = fixture.configuration(&[]).await;
    expect(
        matches!(
            lh_core::resolve_backend(&configuration.get()),
            lh_core::DelegationBackend::Lh
        ),
        "an unconfigured install resolves the lh backend",
    )?;
    let mut writes = fixture.external_writes("silent");
    // The inactive backend's stored keys are inert payload, not a conflict.
    writes.push(("subagents.general.enabled".to_owned(), "true".to_owned()));
    let configuration = fixture.configuration_owned(&writes).await;
    let backend = lh_core::resolve_backend(&configuration.get());
    expect(
        matches!(&backend, lh_core::DelegationBackend::External(entries) if entries.len() == 1),
        "the external backend resolves with its entry despite stored built-in keys",
    )?;
    expect(
        backend.external_entry("fixture").is_some(),
        "the entry resolves by name",
    )
}

async fn entries_resolve_project_over_global() -> Result<(), String> {
    let fixture = Fixture::new("authority");
    let global = vec![
        ("subagents.backend".to_owned(), "external".to_owned(), WriteScope::Global),
        (
            "subagents.external.codex.command".to_owned(),
            "global-codex".to_owned(),
            WriteScope::Global,
        ),
        (
            "subagents.external.codex.args".to_owned(),
            r#"["--global"]"#.to_owned(),
            WriteScope::Global,
        ),
        (
            "subagents.external.gemini.command".to_owned(),
            "gemini-acp".to_owned(),
            WriteScope::Global,
        ),
        (
            "subagents.external.incomplete.description".to_owned(),
            "no command".to_owned(),
            WriteScope::Global,
        ),
    ];
    let configuration = fixture.configuration_scoped(&global).await;
    let entries = lh_core::testing::agents::external::external_entries(&configuration.get());
    expect(entries.len() == 2, "the command-less entry stays out of the catalog")?;
    expect(
        entries[0].name == "codex" && entries[0].command == "global-codex",
        "the global entry resolves",
    )?;
    let mut scoped = global.clone();
    scoped.push((
        "subagents.external.codex.command".to_owned(),
        "project-codex".to_owned(),
        WriteScope::Project,
    ));
    scoped.push((
        "subagents.external.claude.command".to_owned(),
        "claude-acp".to_owned(),
        WriteScope::Project,
    ));
    let configuration = fixture.configuration_scoped(&scoped).await;
    let entries = lh_core::testing::agents::external::external_entries(&configuration.get());
    expect(entries.len() == 3, "a project entry adds beside the global ones")?;
    let codex = entries.iter().find(|entry| entry.name == "codex").unwrap();
    expect(
        codex.command == "project-codex" && codex.args == vec!["--global".to_owned()],
        "the project command hides the global one while other fields resolve",
    )?;
    let mut changed = codex.clone();
    changed.command = "other".to_owned();
    expect(
        codex.definition_digest() != changed.definition_digest(),
        "the digest covers the definition",
    )
}

async fn the_catalog_switches_and_restores() -> Result<(), String> {
    let fixture = Fixture::new("catalog");
    let builtin = lh_core::catalog_entries(&fixture.configuration(&[]).await.get());
    let mut writes = fixture.external_writes("silent");
    writes.push(("subagents.default_model".to_owned(), "acme/m1".to_owned()));
    let external = lh_core::catalog_entries(&fixture.configuration_owned(&writes).await.get());
    expect(external.len() == 1, "the external catalog lists only the entries")?;
    expect(
        external[0].name == "fixture"
            && external[0].harness.as_deref() == Some(fixture.agent_command().as_str())
            && external[0].model.is_none()
            && external[0].access == ChildAccess::Write
            && external[0].enabled,
        "the entry shows its harness instead of an lh model",
    )?;
    let restored = lh_core::catalog_entries(
        &fixture
            .configuration(&[("subagents.backend", "lh"), ("subagents.default_model", "acme/m1")])
            .await
            .get(),
    );
    expect(
        restored.len() == builtin.len()
            && restored.iter().zip(&builtin).all(|(a, b)| a.name == b.name)
            && restored[0].model.as_deref() == Some("acme/m1"),
        "switching back to lh restores the built-in catalog with its model keys",
    )
}

/// Drives the subagent tool against the fixture entry with a scripted gate.
async fn tool_run(
    fixture: &Fixture,
    profile: &str,
    arguments: serde_json::Value,
    answerer: Arc<ScriptedAnswerer>,
    reviewer: Arc<dyn lh_core::Reviewer>,
    extra_writes: &[(&str, &str)],
) -> Result<lh_core::ToolResult, String> {
    let mut writes = fixture.external_writes(profile);
    writes.extend(extra_writes.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    let configuration = fixture.configuration_owned(&writes).await;
    let database = fixture.parent_database().await;
    let call_entry = fixture.call_entry(&database).await;
    let gate = fixture
        .gate(&database, &configuration, answerer, reviewer)
        .await;
    let registry = fixture.registry(&database, &configuration, Arc::clone(&gate)).await;
    let spawner = Arc::new(registry) as Arc<dyn ChildSpawner>;
    let tool = SubagentTool::new(
        spawner,
        configuration.clone(),
        bootstrap::open_catalog_store(&bootstrap::open_user_database(&fixture.home)),
        ProviderSet::new(Vec::new()).0,
    );
    let call = ToolCall {
        call_id: "call-1".to_owned(),
        tool_name: "subagent".to_owned(),
        arguments: arguments.to_string(),
    };
    let output = OutputRecorder::new(&database);
    let context = ToolCallContext {
        call_entry,
        now: now(),
        interrupt: Arc::new(AtomicBool::new(false)),
        approval: gate.approver(),
        output: &output,
        progress: ToolProgress::new(
            Arc::clone(&fixture.events) as Arc<dyn lh_core::EventSink>,
            "call-1".to_owned(),
        ),
    };
    Ok(tool.execute(&call, &context).await)
}

async fn a_spawn_prompts_with_the_entry_named() -> Result<(), String> {
    let fixture = Fixture::new("spawn-prompt");
    let answerer = ScriptedAnswerer::new(vec![Answer::Once, Answer::Once]);
    let result = tool_run(
        &fixture,
        "silent",
        json!({"agent": "fixture", "task": "trace the bug"}),
        Arc::clone(&answerer),
        Arc::new(FixedReviewer(VerdictKind::Ask)),
        &[],
    )
    .await?;
    expect(
        result.execution_outcome == ExecutionOutcome::Completed,
        "the approved spawn completes",
    )?;
    let prompts = answerer.prompts.lock().unwrap().clone();
    expect(
        prompts.iter().any(|(kind, resource)| kind == "subagent-write" && resource == "fixture"),
        "the spawn prompts with the entry named",
    )?;
    expect(
        result.child.as_ref().unwrap().model == fixture.agent_command(),
        "the child report shows the harness instead of an lh model",
    )
}

async fn a_denied_spawn_starts_nothing() -> Result<(), String> {
    let fixture = Fixture::new("spawn-denied");
    let answerer = ScriptedAnswerer::new(vec![Answer::Reject]);
    let result = tool_run(
        &fixture,
        "silent",
        json!({"agent": "fixture", "task": "trace the bug"}),
        Arc::clone(&answerer),
        Arc::new(FixedReviewer(VerdictKind::Ask)),
        &[],
    )
    .await?;
    expect(
        result.execution_outcome == ExecutionOutcome::Rejected,
        "the denied spawn is rejected",
    )?;
    let database = fixture.parent_database().await;
    let active = ChildRuns::new(&database).active().await.unwrap();
    expect(active.is_empty(), "a denial starts no child")?;
    expect(
        !fixture.pidfile("silent").exists(),
        "a denial starts no adapter process",
    )
}

async fn a_caller_model_override_is_refused() -> Result<(), String> {
    let fixture = Fixture::new("override");
    let answerer = ScriptedAnswerer::new(vec![]);
    let result = tool_run(
        &fixture,
        "silent",
        json!({"agent": "fixture", "task": "trace the bug", "model": "acme/m1"}),
        Arc::clone(&answerer),
        Arc::new(FixedReviewer(VerdictKind::Ask)),
        &[],
    )
    .await?;
    expect(
        result.execution_outcome == ExecutionOutcome::Rejected,
        "the model override is refused",
    )?;
    let text = result.bounded_output.unwrap_or_default();
    expect(
        text.contains("model") && text.contains("fixture"),
        "the refusal is actionable",
    )?;
    expect(answerer.prompt_count() == 0, "the refusal needs no prompt")
}

/// A foreground registry spawn against the fixture, with a scripted gate.
async fn foreground_run(
    fixture: &Fixture,
    profile: &str,
    task: &str,
    answers: Vec<Answer>,
    reviewer: VerdictKind,
    extra_writes: &[(&str, &str)],
) -> Result<(lh_core::testing::agents::ChildRunResult, Arc<ScriptedAnswerer>), String> {
    let mut writes = fixture.external_writes(profile);
    writes.extend(extra_writes.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    let configuration = fixture.configuration_owned(&writes).await;
    let database = fixture.parent_database().await;
    let call_entry = fixture.call_entry(&database).await;
    let answerer = ScriptedAnswerer::new(answers);
    let gate = fixture
        .gate(
            &database,
            &configuration,
            Arc::clone(&answerer) as Arc<dyn lh_core::Answerer>,
            Arc::new(FixedReviewer(reviewer)),
        )
        .await;
    let registry = fixture.registry(&database, &configuration, gate).await;
    let outcome = registry
        .spawn(fixture.request(task, false, call_entry))
        .await
        .map_err(|error| error.to_string())?;
    match outcome {
        lh_core::testing::agents::ChildSpawnOutcome::Completed(result) => Ok((result, answerer)),
        lh_core::testing::agents::ChildSpawnOutcome::Running { .. } => {
            Err("a foreground spawn detached unexpectedly".to_owned())
        }
    }
}

async fn a_full_v2_turn_returns_the_report() -> Result<(), String> {
    let fixture = Fixture::new("v2-turn");
    let (result, answerer) =
        foreground_run(&fixture, "v2", "find the gate", vec![Answer::Once], VerdictKind::Ask, &[])
            .await?;
    expect(result.status == TaskState::Completed, "the v2 turn completes")?;
    expect(
        result.report.contains("report: find the gate")
            && result.report.contains("approved=allow-once")
            && result.report.contains("marker=entry-env"),
        "the report crosses with the approved option and the entry env",
    )?;
    expect(result.usage.is_none(), "stable ACP carries no token telemetry: usage is unavailable")?;
    let prompts = answerer.prompts.lock().unwrap().clone();
    expect(
        prompts.iter().any(|(kind, resource)| kind == "external-permission" && resource.contains("fixture")),
        "the harness permission routes through the parent gate",
    )?;
    let database = fixture.parent_database().await;
    let record = ChildRuns::new(&database)
        .child(&result.summary.child_id)
        .await
        .unwrap()
        .unwrap();
    expect(
        record.state == TaskState::Completed && record.native_session_id.as_deref() == Some("native-1"),
        "the record stores the native session id",
    )?;
    let child_database = bootstrap::open_session(
        &lh_core::sessions_directory(&fixture.root),
        &result.summary.child_id,
        TimestampMs(0),
    )
    .await
    .unwrap();
    let entries = EntryTree::new(&child_database)
        .entries_after(None, std::num::NonZeroU16::MAX)
        .await
        .unwrap();
    let brief = entries.iter().find(|entry| entry.kind == EntryKind::UserMessage).unwrap();
    let report = entries.iter().find(|entry| entry.kind == EntryKind::AssistantMessage).unwrap();
    expect(
        entry_text(brief).unwrap().contains("find the gate")
            && entry_text(report).unwrap().contains("report: find the gate"),
        "the child session records the brief and the report",
    )
}

async fn a_v1_agent_negotiates_the_fallback() -> Result<(), String> {
    let fixture = Fixture::new("v1-fallback");
    let (result, _) =
        foreground_run(&fixture, "v1", "v1 task", vec![Answer::Once], VerdictKind::Ask, &[])
            .await?;
    expect(
        result.status == TaskState::Completed && result.report.contains("report: v1 task"),
        "the v2-preferred connector falls back to v1 and completes the turn",
    )
}

async fn a_permission_deny_reaches_the_harness() -> Result<(), String> {
    let fixture = Fixture::new("deny");
    let (result, _) =
        foreground_run(&fixture, "v2", "denied task", vec![Answer::Reject], VerdictKind::Ask, &[])
            .await?;
    expect(
        result.status == TaskState::Interrupted
            && result.report.contains("denied=deny-once"),
        "a deny selects reject_once and the harness cancels its turn",
    )
}

async fn an_unmatched_option_answers_cancelled() -> Result<(), String> {
    let fixture = Fixture::new("unmatched");
    let (result, _) = foreground_run(
        &fixture,
        "reject-only",
        "unmatched task",
        vec![Answer::Once],
        VerdictKind::Ask,
        &[],
    )
    .await?;
    expect(
        result.status == TaskState::Interrupted && result.report.contains("cancelled"),
        "an allow with no allow option answers cancelled, never an invented grant",
    )
}

async fn transport_loss_fails_closed() -> Result<(), String> {
    let fixture = Fixture::new("transport-loss");
    let (result, _) =
        foreground_run(&fixture, "die", "lost task", vec![], VerdictKind::Ask, &[])
            .await?;
    expect(
        result.status == TaskState::Failed && result.report.contains("failed"),
        "adapter death fails the child closed with a visible reason",
    )
}

async fn an_idle_child_holds_no_adapter_process() -> Result<(), String> {
    let fixture = Fixture::new("idle-process");
    let (result, _) =
        foreground_run(&fixture, "silent", "idle task", vec![], VerdictKind::Ask, &[])
            .await?;
    expect(result.status == TaskState::Completed, "the turn completes")?;
    expect(
        process_gone(&fixture.pidfile("silent")).await,
        "the adapter process is gone once the child is idle",
    )
}

async fn background_completion_and_reattach() -> Result<(), String> {
    let fixture = Fixture::new("reattach");
    let writes = fixture.external_writes("silent");
    let configuration = fixture.configuration_owned(&writes).await;
    let database = fixture.parent_database().await;
    let call_entry = fixture.call_entry(&database).await;
    let gate = fixture
        .gate(
            &database,
            &configuration,
            Arc::new(UnavailableAnswerer),
            Arc::new(FixedReviewer(VerdictKind::Ask)),
        )
        .await;
    let registry = fixture.registry(&database, &configuration, gate).await;
    let outcome = registry
        .spawn(fixture.request("background task", true, call_entry))
        .await
        .map_err(|error| error.to_string())?;
    let (summary, completion) = match outcome {
        lh_core::testing::agents::ChildSpawnOutcome::Running { summary, completion } => {
            (summary, completion)
        }
        _ => return Err("a background spawn returns running".to_owned()),
    };
    let first = completion.wait().await.ok_or("the completion was lost")?;
    expect(
        first.status == TaskState::Completed && first.report.contains("report: background task"),
        "the background child completes with its report",
    )?;
    let admitted = fixture
        .events
        .snapshot()
        .iter()
        .any(|event| matches!(event, lh_core::SessionEvent::ChildCompleted { notification, .. } if notification.contains("report: background task")));
    expect(admitted, "the completion admits a parent notification")?;
    let mut continuation = fixture.request("continue the work", false, call_entry);
    continuation.child_id = Some(summary.child_id.clone());
    let outcome = registry
        .spawn(continuation)
        .await
        .map_err(|error| error.to_string())?;
    let second = match outcome {
        lh_core::testing::agents::ChildSpawnOutcome::Completed(result) => result,
        _ => return Err("the continuation runs foreground".to_owned()),
    };
    expect(
        second.status == TaskState::Completed
            && second.report.contains("session=native-1")
            && second.report.contains("continue the work"),
        "the continuation reattaches the harness's native session",
    )
}

async fn a_v1_load_replay_stays_out_of_the_report() -> Result<(), String> {
    let fixture = Fixture::new("replay");
    let (first, _) =
        foreground_run(&fixture, "v1-load", "first task", vec![Answer::Once], VerdictKind::Ask, &[])
            .await?;
    expect(first.status == TaskState::Completed, "the first turn completes")?;
    let writes = fixture.external_writes("v1-load");
    let configuration = fixture.configuration_owned(&writes).await;
    let database = fixture.parent_database().await;
    let call_entry = fixture.call_entry(&database).await;
    let answerer = ScriptedAnswerer::new(vec![Answer::Once]);
    let gate = fixture
        .gate(
            &database,
            &configuration,
            Arc::clone(&answerer) as Arc<dyn lh_core::Answerer>,
            Arc::new(FixedReviewer(VerdictKind::Ask)),
        )
        .await;
    let registry = fixture.registry(&database, &configuration, gate).await;
    let mut continuation = fixture.request("second task", false, call_entry);
    continuation.child_id = Some(first.summary.child_id.clone());
    let outcome = registry
        .spawn(continuation)
        .await
        .map_err(|error| error.to_string())?;
    let second = match outcome {
        lh_core::testing::agents::ChildSpawnOutcome::Completed(result) => result,
        _ => return Err("the continuation runs foreground".to_owned()),
    };
    expect(
        second.status == TaskState::Completed
            && second.report.contains("report: second task")
            && !second.report.contains("replay-history"),
        "the v1 load replay never enters the report",
    )
}

async fn continuation_without_reattach_fails() -> Result<(), String> {
    let fixture = Fixture::new("no-reattach");
    let (first, _) = foreground_run(
        &fixture,
        "v1-no-reattach",
        "first task",
        vec![Answer::Once],
        VerdictKind::Ask,
        &[],
    )
    .await?;
    expect(first.status == TaskState::Completed, "the first turn completes")?;
    let writes = fixture.external_writes("v1-no-reattach");
    let configuration = fixture.configuration_owned(&writes).await;
    let database = fixture.parent_database().await;
    let call_entry = fixture.call_entry(&database).await;
    let gate = fixture
        .gate(
            &database,
            &configuration,
            Arc::new(UnavailableAnswerer),
            Arc::new(FixedReviewer(VerdictKind::Ask)),
        )
        .await;
    let registry = fixture.registry(&database, &configuration, gate).await;
    let mut continuation = fixture.request("second task", false, call_entry);
    continuation.child_id = Some(first.summary.child_id.clone());
    let outcome = registry
        .spawn(continuation)
        .await
        .map_err(|error| error.to_string())?;
    let second = match outcome {
        lh_core::testing::agents::ChildSpawnOutcome::Completed(result) => result,
        _ => return Err("the continuation runs foreground".to_owned()),
    };
    expect(
        second.status == TaskState::Failed && second.report.contains("cannot be continued"),
        "a harness without load/resume refuses continuation with an actionable message",
    )
}

async fn a_workflow_runs_an_external_child() -> Result<(), String> {
    let fixture = Fixture::new("workflow");
    let writes = fixture.external_writes("silent");
    let configuration = fixture.configuration_owned(&writes).await;
    let database = fixture.parent_database().await;
    let call_entry = fixture.call_entry(&database).await;
    let gate = fixture
        .gate(
            &database,
            &configuration,
            ScriptedAnswerer::new(vec![Answer::Once]),
            Arc::new(FixedReviewer(VerdictKind::Ask)),
        )
        .await;
    let registry = fixture.registry(&database, &configuration, Arc::clone(&gate)).await;
    let outcome = lh_core::testing::workflows::run(lh_core::testing::workflows::WorkflowRun {
        run_id: None,
        name: "external-run".to_owned(),
        origin: lh_core::WorkflowOrigin::User,
        script: r#"return agent({agent = "fixture", prompt = "workflow task", label = "wf"})"#
            .to_owned(),
        arguments: json!({}),
        budget_tokens: None,
        approver: gate.approver(),
        call_entry,
        spawner: Arc::new(registry) as Arc<dyn ChildSpawner>,
        configuration: configuration.clone(),
        catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(&fixture.home)),
        providers: ProviderSet::new(Vec::new()).0,
        database: database.clone(),
        events: Arc::clone(&fixture.events) as Arc<dyn lh_core::EventSink>,
        interrupt: Arc::new(AtomicBool::new(false)),
        now: now(),
    })
    .await
    .map_err(|error| error.to_string())?;
    expect(
        outcome.state == lh_core::WorkflowRunState::Completed
            && outcome.result.unwrap_or_default().contains("report: workflow task"),
        "the workflow's external child returns its report to the script",
    )
}

async fn yolo_runs_a_harness_permission_unreviewed() -> Result<(), String> {
    let fixture = Fixture::new("yolo");
    let (result, answerer) = foreground_run(
        &fixture,
        "v2",
        "yolo task",
        vec![],
        VerdictKind::Ask,
        &[("approval.mode", "yolo")],
    )
    .await?;
    expect(
        result.status == TaskState::Completed && result.report.contains("approved=allow-once"),
        "yolo authorizes the harness permission without a prompt",
    )?;
    expect(answerer.prompt_count() == 0, "yolo never asks the user")
}

async fn auto_reviews_a_harness_permission() -> Result<(), String> {
    let fixture = Fixture::new("auto");
    let (result, answerer) = foreground_run(
        &fixture,
        "v2",
        "auto task",
        vec![],
        VerdictKind::Allow,
        &[("approval.mode", "auto")],
    )
    .await?;
    expect(
        result.status == TaskState::Completed && result.report.contains("approved=allow-once"),
        "auto runs the harness permission on a reviewer allow",
    )?;
    expect(answerer.prompt_count() == 0, "the reviewer decision needs no user prompt")
}

async fn the_entry_digest_keys_the_project_grant() -> Result<(), String> {
    let fixture = Fixture::new("grant");
    let answerer = ScriptedAnswerer::new(vec![
        Answer::Forever(StoredGrantScope::Project),
        Answer::Once,
        Answer::Once,
    ]);
    // First spawn: the write-spawn grant lands in the project store.
    let result = tool_run(
        &fixture,
        "silent",
        json!({"agent": "fixture", "task": "first"}),
        Arc::clone(&answerer),
        Arc::new(FixedReviewer(VerdictKind::Ask)),
        &[("approval.mode", "allow_edits")],
    )
    .await?;
    expect(result.execution_outcome == ExecutionOutcome::Completed, "the first spawn completes")?;
    // Second spawn, same definition: the stored grant lifts the spawn prompt.
    let result = tool_run(
        &fixture,
        "silent",
        json!({"agent": "fixture", "task": "second"}),
        Arc::clone(&answerer),
        Arc::new(FixedReviewer(VerdictKind::Ask)),
        &[("approval.mode", "allow_edits")],
    )
    .await?;
    expect(result.execution_outcome == ExecutionOutcome::Completed, "the granted spawn completes")?;
    expect(
        answerer.prompt_count() == 1,
        "the project grant keyed by the entry digest lifts the second spawn prompt",
    )?;
    // Editing the entry's args changes the digest and re-prompts.
    let mut edited = fixture.external_writes("silent");
    edited.retain(|(key, _)| key != "subagents.external.fixture.args");
    edited.push((
        "subagents.external.fixture.args".to_owned(),
        r#"["agent","silent","--edited"]"#.to_owned(),
    ));
    let mut scoped: Vec<(String, String, WriteScope)> = edited
        .into_iter()
        .map(|(key, value)| (key, value, WriteScope::Project))
        .collect();
    scoped.push((
        "approval.mode".to_owned(),
        "allow_edits".to_owned(),
        WriteScope::Project,
    ));
    let configuration = fixture.configuration_scoped(&scoped).await;
    let database = fixture.parent_database().await;
    let call_entry = fixture.call_entry(&database).await;
    let gate = fixture
        .gate(
            &database,
            &configuration,
            Arc::clone(&answerer) as Arc<dyn lh_core::Answerer>,
            Arc::new(FixedReviewer(VerdictKind::Ask)),
        )
        .await;
    let registry = fixture.registry(&database, &configuration, Arc::clone(&gate)).await;
    let tool = SubagentTool::new(
        Arc::new(registry) as Arc<dyn ChildSpawner>,
        configuration.clone(),
        bootstrap::open_catalog_store(&bootstrap::open_user_database(&fixture.home)),
        ProviderSet::new(Vec::new()).0,
    );
    let call = ToolCall {
        call_id: "call-3".to_owned(),
        tool_name: "subagent".to_owned(),
        arguments: json!({"agent": "fixture", "task": "third"}).to_string(),
    };
    let output = OutputRecorder::new(&database);
    let context = ToolCallContext {
        call_entry,
        now: now(),
        interrupt: Arc::new(AtomicBool::new(false)),
        approval: gate.approver(),
        output: &output,
        progress: ToolProgress::new(
            Arc::clone(&fixture.events) as Arc<dyn lh_core::EventSink>,
            "call-3".to_owned(),
        ),
    };
    let result = tool.execute(&call, &context).await;
    expect(result.execution_outcome == ExecutionOutcome::Completed, "the edited spawn completes")?;
    expect(
        answerer.prompt_count() == 2,
        "an edited entry definition invalidates the project grant",
    )
}