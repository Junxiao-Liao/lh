#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use lh_cli::app::effect::Effect;
use lh_cli::app::state::{AppState, EngineMessage, Overlay};
use lh_cli::app::update::{Event, update};
use lh_cli::terminal::{Input, Key};
use lh_cli::transcript::Block;
use lh_core::{
    ResearchDepth, ResearchOutcome, ResearchRunId, ResearchRunState, ResearchSummary,
    SessionEvent, StopReason, VerificationReport,
};

fn key(state: &mut AppState, key: Key) -> Vec<Effect> {
    update(state, Event::Input(Input::Key(key)))
}

fn engine(state: &mut AppState, message: EngineMessage) -> Vec<Effect> {
    update(state, Event::Engine(message))
}

#[test]
fn research_command_is_registered_and_opens_depth_picker() {
    assert!(lh_cli::commands::find("research").is_some());
    let mut state = common::test_state();
    state
        .sessions
        .get_mut("test")
        .unwrap()
        .composer
        .insert("/research");
    let effects = key(&mut state, Key::Enter);
    assert!(effects.is_empty());
    assert!(matches!(state.overlay, Some(Overlay::Research(_))));
    if let Some(Overlay::Research(flow)) = &state.overlay {
        let lines = lh_cli::research::overlay_lines(flow, 70, &state.theme);
        let rendered = lines
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(rendered.contains("quick"));
        assert!(rendered.contains("standard"));
        assert!(rendered.contains("deep"));
        assert!(rendered.contains("very_deep"));
    }
}

#[test]
fn depth_picker_selects_very_deep_and_launches_with_question() {
    let mut state = common::test_state();
    state
        .sessions
        .get_mut("test")
        .unwrap()
        .composer
        .insert("/research");
    key(&mut state, Key::Enter);
    key(&mut state, Key::Down);
    key(&mut state, Key::Down);
    key(&mut state, Key::Enter);
    for ch in "Compare async runtimes".chars() {
        key(&mut state, Key::Char(ch));
    }
    let effects = key(&mut state, Key::Enter);
    assert!(state.overlay.is_none());
    assert!(matches!(
        &effects[0],
        Effect::RunResearch { session, launch }
            if session == "test"
                && launch.depth == Some(ResearchDepth::VeryDeep)
                && launch.question.as_deref() == Some("Compare async runtimes")
    ));
}

#[test]
fn direct_research_depth_and_resume_arguments_launch_without_overlay() {
    let mut state = common::test_state();
    state
        .sessions
        .get_mut("test")
        .unwrap()
        .composer
        .insert("/research deep Explain Turso storage");
    let effects = key(&mut state, Key::Enter);
    assert!(matches!(
        &effects[0],
        Effect::RunResearch { launch, .. }
            if launch.depth == Some(ResearchDepth::Deep)
                && launch.question.as_deref() == Some("Explain Turso storage")
    ));

    let mut state = common::test_state();
    state
        .sessions
        .get_mut("test")
        .unwrap()
        .composer
        .insert("/research resume research-1-abcd1234");
    let effects = key(&mut state, Key::Enter);
    assert!(matches!(
        &effects[0],
        Effect::RunResearch { launch, .. }
            if launch
                .resume
                .as_ref()
                .map(|id| id.as_str())
                == Some("research-1-abcd1234")
    ));
}

#[test]
fn research_progress_and_completion_update_status_and_transcript() {
    let mut state = common::test_state();
    let summary = ResearchSummary {
        run_id: ResearchRunId::new("research-1-aa11bb22").unwrap(),
        question: "Explain Turso".to_owned(),
        depth: ResearchDepth::Deep,
        state: ResearchRunState::Running,
        stop_reason: None,
        phase: Some("round 1: gather".to_owned()),
        round: 1,
        tokens_spent: 1_200,
        token_budget: 140_000,
        passages_retained: 3,
    };
    engine(
        &mut state,
        EngineMessage::Session {
            session: "test".to_owned(),
            event: SessionEvent::ResearchUpdated { research: summary },
        },
    );
    let status = state.status_message.as_deref().unwrap();
    assert!(status.contains("deep"));
    assert!(status.contains("round 1: gather"));

    engine(
        &mut state,
        EngineMessage::ResearchFinished {
            session: "test".to_owned(),
            result: Ok(Box::new(ResearchOutcome {
                run_id: ResearchRunId::new("research-1-aa11bb22").unwrap(),
                depth: ResearchDepth::Deep,
                state: ResearchRunState::Completed,
                stop_reason: StopReason::AnsweredGaps,
                tokens_spent: 2_500,
                token_budget: 140_000,
                tool_calls: 4,
                passages_retained: 3,
                report_markdown: "# Research Report\n- Finding [p-12345678]".to_owned(),
                verification: VerificationReport::default(),
            })),
        },
    );
    assert!(state.status_message.is_none());
    assert!(state.sessions["test"].transcript.blocks().iter().any(|block| matches!(
        block,
        Block::System { text } if text.contains("answered_gaps") && text.contains("[p-12345678]")
    )));
}
