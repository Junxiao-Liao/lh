#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use lh_cli::app::effect::Effect;
use lh_cli::app::state::{EngineMessage, Overlay};
use lh_cli::app::update::{Event, update};
use lh_cli::terminal::{Input, Key};
use lh_cli::transcript::Block;
use lh_core::{
    ContextReport, ContextSection, ContextSectionKind, SessionEvent, Usage, UsageBaseline,
};

fn key(state: &mut lh_cli::app::state::AppState, key: Key) -> Vec<Effect> {
    update(state, Event::Input(Input::Key(key)))
}

fn report(window: Option<u64>, baseline: Option<UsageBaseline>) -> ContextReport {
    ContextReport {
        sections: vec![
            ContextSection { kind: ContextSectionKind::Guidance, present: false, estimated_tokens: 0 },
            ContextSection { kind: ContextSectionKind::MemoryIndex, present: false, estimated_tokens: 0 },
            ContextSection { kind: ContextSectionKind::Plan, present: true, estimated_tokens: 20 },
            ContextSection { kind: ContextSectionKind::ToolSchemas, present: false, estimated_tokens: 0 },
            ContextSection { kind: ContextSectionKind::Conversation, present: true, estimated_tokens: 80 },
        ],
        baseline,
        total_estimated: 100,
        window,
        free_space: window.map(|window| window.saturating_sub(100)),
    }
}

fn render_text(state: &lh_cli::app::state::AppState) -> String {
    let Some(Overlay::Context { report, scroll }) = &state.overlay else {
        panic!("expected the context overlay");
    };
    let lines = lh_cli::context::render(report, 60, &state.theme);
    lines
        .iter()
        .skip(*scroll)
        .flat_map(|line| line.spans.iter().map(|span| span.content.to_string()))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_context_command_loads_the_report_without_mutation() {
    let mut state = common::test_state();
    for character in "/context".chars() {
        key(&mut state, Key::Char(character));
    }
    let effects = key(&mut state, Key::Enter);
    assert!(matches!(effects.as_slice(), [Effect::LoadContext { session }] if session == "test"));
    assert!(state.overlay.is_none());

    let effects = update(
        &mut state,
        Event::Engine(EngineMessage::ContextLoaded {
            session: "test".to_owned(),
            report: Ok(report(None, None)),
        }),
    );
    assert!(effects.is_empty());
    let text = render_text(&state);
    assert!(text.contains("session plan"));
    assert!(text.contains("absent"));
    assert!(text.contains("window unavailable"));
    assert!(text.contains("estimated"));
    assert!(state.sessions["test"].transcript.blocks().is_empty());
}

#[test]
fn the_baseline_split_renders_reported_plus_estimated() {
    let mut state = common::test_state();
    let baseline = UsageBaseline {
        reported: Usage { uncached_input: 100, cache_read: 50, cache_write: 10, output: 20, reasoning: None },
        trailing_estimate: 12,
    };
    update(
        &mut state,
        Event::Engine(EngineMessage::ContextLoaded {
            session: "test".to_owned(),
            report: Ok(report(Some(10_000), Some(baseline))),
        }),
    );
    let text = render_text(&state);
    assert!(text.contains("reported 180"));
    assert!(text.contains("12 trailing"));
    assert!(text.contains("window 10000"));
    assert!(text.contains("free"));
}

#[test]
fn esc_closes_the_view_and_errors_surface_as_status() {
    let mut state = common::test_state();
    update(
        &mut state,
        Event::Engine(EngineMessage::ContextLoaded {
            session: "test".to_owned(),
            report: Ok(report(None, None)),
        }),
    );
    let effects = key(&mut state, Key::Esc);
    assert!(effects.is_empty());
    assert!(state.overlay.is_none());

    update(
        &mut state,
        Event::Engine(EngineMessage::ContextLoaded {
            session: "test".to_owned(),
            report: Err("store unavailable".to_owned()),
        }),
    );
    assert!(state.overlay.is_none());
    assert_eq!(state.status_message.as_deref(), Some("store unavailable"));
}

#[test]
fn compaction_notices_render_as_system_rows() {
    let mut state = common::test_state();
    update(
        &mut state,
        Event::Engine(EngineMessage::Session {
            session: "test".to_owned(),
            event: SessionEvent::CompactionCompleted { ordinal: lh_core::EntryOrdinal(9) },
        }),
    );
    update(
        &mut state,
        Event::Engine(EngineMessage::Session {
            session: "test".to_owned(),
            event: SessionEvent::CompactionFailed { message: "summary too large".to_owned() },
        }),
    );
    let blocks = state.sessions["test"].transcript.blocks();
    assert!(matches!(&blocks[0], Block::System { text } if text.contains("compacted")));
    assert!(matches!(&blocks[1], Block::System { text } if text.contains("summary too large")));
}

#[test]
fn the_compact_command_requests_a_pass_with_instructions() {
    let mut state = common::test_state();
    for character in "/compact".chars() {
        key(&mut state, Key::Char(character));
    }
    key(&mut state, Key::Enter);
    for character in "focus on constraints".chars() {
        key(&mut state, Key::Char(character));
    }
    let effects = key(&mut state, Key::Enter);
    assert!(matches!(effects.as_slice(), [Effect::RequestCompaction { session, instructions }]
        if session == "test" && instructions.as_deref() == Some("focus on constraints")));

    let effects = update(
        &mut state,
        Event::Engine(EngineMessage::CompactionRequested {
            session: "test".to_owned(),
            result: Ok(lh_core::CompactionOutcome::Pending),
        }),
    );
    assert!(effects.is_empty());
    assert!(state.status_message.as_deref().is_some_and(|message| message.contains("boundary")));
}