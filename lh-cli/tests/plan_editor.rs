#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use lh_cli::app::state::{EngineMessage, Overlay};
use lh_cli::app::update::{Event, update};
use lh_cli::plans::{PlanEditor, PlanOutcome, header};
use lh_cli::terminal::{Input, Key};
use lh_cli::transcript::{Block, RenderCache, Transcript, render_viewport};
use lh_core::{PlanEntry, PlanEntryPriority, PlanEntryStatus, SessionEvent};

fn entry(content: &str, status: PlanEntryStatus, priority: PlanEntryPriority) -> PlanEntry {
    PlanEntry {
        content: content.to_owned(),
        priority,
        status,
    }
}

fn entries() -> Vec<PlanEntry> {
    vec![
        entry("survey", PlanEntryStatus::Completed, PlanEntryPriority::High),
        entry("implement", PlanEntryStatus::InProgress, PlanEntryPriority::Medium),
        entry("verify", PlanEntryStatus::Pending, PlanEntryPriority::Low),
    ]
}

fn key(state: &mut lh_cli::app::state::AppState, key: Key) -> Vec<lh_cli::app::effect::Effect> {
    update(state, Event::Input(Input::Key(key)))
}

#[test]
fn the_plan_command_opens_the_editor_with_the_loaded_entries() {
    let mut state = common::test_state();
    let effects = update(
        &mut state,
        Event::Input(Input::Key(Key::Char('/'))),
    );
    assert!(effects.is_empty());
    for character in "plan".chars() {
        key(&mut state, Key::Char(character));
    }
    let effects = key(&mut state, Key::Enter);
    assert!(matches!(effects.as_slice(), [lh_cli::app::effect::Effect::LoadPlan { session }] if session == "test"));

    let effects = update(
        &mut state,
        Event::Engine(EngineMessage::PlanLoaded { session: "test".to_owned(), entries: entries() }),
    );
    assert!(effects.is_empty());
    let Some(Overlay::Plan(editor)) = &state.overlay else {
        panic!("expected the plan editor overlay");
    };
    assert_eq!(editor.entries.len(), 3);
}

#[test]
fn a_read_only_session_refuses_the_plan_command() {
    let mut state = common::test_state();
    state.sessions.get_mut("test").unwrap().read_only = true;
    for character in "/plan".chars() {
        key(&mut state, Key::Char(character));
    }
    let effects = key(&mut state, Key::Enter);
    assert!(effects.is_empty());
    assert!(state.overlay.is_none());
    assert!(state.status_message.is_some());
}

#[test]
fn editor_mutations_write_the_whole_list_and_stay_open() {
    let mut state = common::test_state();
    update(
        &mut state,
        Event::Engine(EngineMessage::PlanLoaded { session: "test".to_owned(), entries: entries() }),
    );
    let effects = key(&mut state, Key::Char(' '));
    let [lh_cli::app::effect::Effect::WritePlan { session, entries: written }] = effects.as_slice() else {
        panic!("expected a plan write");
    };
    assert_eq!(session, "test");
    assert_eq!(written[0].status, PlanEntryStatus::Pending);
    assert!(matches!(state.overlay, Some(Overlay::Plan(_))));

    let effects = key(&mut state, Key::Char('a'));
    assert!(matches!(effects.as_slice(), [lh_cli::app::effect::Effect::WritePlan { entries, .. }] if entries.len() == 4));
    let effects = key(&mut state, Key::Char('d'));
    assert!(matches!(effects.as_slice(), [lh_cli::app::effect::Effect::WritePlan { entries, .. }] if entries.len() == 3));

    let effects = key(&mut state, Key::Esc);
    assert!(effects.is_empty());
    assert!(state.overlay.is_none());
}

#[test]
fn content_editing_confirms_with_enter_and_cancels_with_esc() {
    let mut state = common::test_state();
    update(
        &mut state,
        Event::Engine(EngineMessage::PlanLoaded { session: "test".to_owned(), entries: entries() }),
    );
    key(&mut state, Key::Enter);
    for character in " renamed".chars() {
        key(&mut state, Key::Char(character));
    }
    let effects = key(&mut state, Key::Enter);
    assert!(matches!(effects.as_slice(), [lh_cli::app::effect::Effect::WritePlan { entries, .. }] if entries[0].content == "survey renamed"));

    key(&mut state, Key::Enter);
    key(&mut state, Key::Char('x'));
    let effects = key(&mut state, Key::Esc);
    assert!(effects.is_empty());
    assert!(matches!(state.overlay, Some(Overlay::Plan(_))));
    let Some(Overlay::Plan(editor)) = &state.overlay else {
        panic!("expected the plan editor overlay");
    };
    assert_eq!(editor.entries[0].content, "survey renamed");
    assert!(editor.edit.is_none());
}

#[test]
fn a_live_plan_update_replaces_the_checklist_block_in_place() {
    let mut transcript = Transcript::new(100);
    transcript.push(Block::User { text: "plan the work".to_owned() });
    transcript.plan_updated(entries());
    transcript.push(Block::Assistant { text: "working".to_owned() });
    assert_eq!(transcript.blocks().len(), 3);

    let mut updated = entries();
    updated[1].status = PlanEntryStatus::Completed;
    transcript.plan_updated(updated.clone());
    assert_eq!(transcript.blocks().len(), 3);
    let Block::Plan { entries: stored } = &transcript.blocks()[1] else {
        panic!("expected the plan block at its original position");
    };
    assert_eq!(stored, &updated);

    transcript.plan_updated(Vec::new());
    let Block::Plan { entries: stored } = &transcript.blocks()[1] else {
        panic!("a cleared plan keeps the block");
    };
    assert!(stored.is_empty());
}

#[test]
fn a_session_event_updates_the_transcript_checklist() {
    let mut state = common::test_state();
    update(
        &mut state,
        Event::Engine(EngineMessage::Session {
            session: "test".to_owned(),
            event: SessionEvent::PlanUpdated { entries: entries() },
        }),
    );
    let session = state.active_session().unwrap();
    assert!(matches!(session.transcript.blocks().last(), Some(Block::Plan { entries }) if entries.len() == 3));
}

#[test]
fn the_checklist_renders_at_narrow_width_and_reflects_edits() {
    let theme = lh_cli::theme::builtin("dark").unwrap();
    let mut transcript = Transcript::new(100);
    transcript.plan_updated(entries());
    let mut cache = RenderCache::new();
    let lines = render_viewport(&transcript, 40, 12, &theme, &mut cache);
    let text: Vec<String> = lines
        .iter()
        .map(|line| line.spans.iter().map(|span| span.content.to_string()).collect())
        .collect();
    assert!(text.iter().any(|line| line.contains("plan · 1/3 completed")));
    assert!(text.iter().any(|line| line.contains("✓ survey · high")));
    assert!(text.iter().any(|line| line.contains("◐ implement")));
    assert!(text.iter().any(|line| line.contains("○ verify · low")));

    let mut edited = entries();
    edited[0].content = "a very long entry content that must wrap within the narrow transcript width".to_owned();
    transcript.plan_updated(edited);
    let lines = render_viewport(&transcript, 40, 20, &theme, &mut cache);
    let text: Vec<String> = lines
        .iter()
        .map(|line| line.spans.iter().map(|span| span.content.to_string()).collect())
        .collect();
    assert!(text.iter().any(|line| line.contains("a very long entry content")));
    assert!(text.iter().all(|line| lh_cli::transcript::display_width(line) <= 40));
}

#[test]
fn the_editor_overlay_renders_the_focus_and_hints() {
    let theme = lh_cli::theme::builtin("dark").unwrap();
    let mut editor = PlanEditor::new(entries());
    editor.move_down();
    let lines = lh_cli::plans::render(&editor, 70, &theme);
    let text: Vec<String> = lines
        .iter()
        .map(|line| line.spans.iter().map(|span| span.content.to_string()).collect())
        .collect();
    assert!(text.iter().any(|line| line.starts_with("> ◐ implement")));
    assert!(text.iter().any(|line| line.contains("esc close")));
    assert_eq!(header(&entries()), "plan · 1/3 completed");
    assert_eq!(header(&[]), "plan · no entries");
    assert!(matches!(PlanEditor::new(Vec::new()).cycle_status(), PlanOutcome::None));
}