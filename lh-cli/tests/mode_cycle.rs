#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use lh_cli::app::effect::Effect;
use lh_cli::app::state::AppState;
use lh_cli::app::update::{Event, update};
use lh_cli::render::draw;
use lh_cli::terminal::{Input, Key};
use lh_cli::transcript::RenderCache;
use lh_core::{ApprovalMode, ApprovalModeKey, WriteScope, bootstrap};
use ratatui::{Terminal, backend::TestBackend};

fn cycle(state: &mut AppState) -> Vec<Effect> {
    update(state, Event::Input(Input::Key(Key::BackTab)))
}

fn mode_write(effects: &[Effect]) -> Option<(String, String, WriteScope)> {
    effects.iter().find_map(|effect| match effect {
        Effect::WriteSetting { key, value, scope } if key == "approval.mode" => {
            Some((key.clone(), value.clone(), *scope))
        }
        _ => None,
    })
}

fn ready_for_auto(state: &mut AppState) {
    state.reviewer_model_configured = true;
    state.auto_study = lh_core::AutoStudy::Never;
}

#[cfg(not(feature = "bundled"))]
#[test]
fn shift_tab_cycles_four_modes_in_the_slim_release() {
    let mut state = common::test_state();
    ready_for_auto(&mut state);
    let mut seen = Vec::new();
    for _ in 0..4 {
        let effects = cycle(&mut state);
        let (_, value, _) = mode_write(&effects).expect("a mode write");
        state.mode = value.clone();
        seen.push(value);
    }
    assert_eq!(seen, vec!["allow_edits", "auto", "yolo", "manual"]);
}

#[cfg(feature = "bundled")]
#[test]
fn shift_tab_cycles_five_modes_in_the_bundled_release() {
    let mut state = common::test_state();
    ready_for_auto(&mut state);
    let mut seen = Vec::new();
    for _ in 0..5 {
        let effects = cycle(&mut state);
        let (_, value, _) = mode_write(&effects).expect("a mode write");
        state.mode = value.clone();
        seen.push(value);
    }
    assert_eq!(seen, vec!["allow_edits", "auto", "more_auto", "yolo", "manual"]);
}

#[test]
fn yolo_cycles_without_a_reviewer_model_or_confirmation() {
    let mut state = common::test_state();
    state.mode = if cfg!(feature = "bundled") { "more_auto" } else { "auto" }.to_owned();
    state.reviewer_model_configured = false;
    let effects = cycle(&mut state);
    assert_eq!(
        mode_write(&effects),
        Some(("approval.mode".to_owned(), "yolo".to_owned(), WriteScope::Project))
    );
}

#[cfg(not(feature = "bundled"))]
#[test]
fn a_stored_more_auto_cycles_back_to_manual_in_the_slim_release() {
    let mut state = common::test_state();
    state.mode = "more_auto".to_owned();
    let effects = cycle(&mut state);
    assert_eq!(
        mode_write(&effects),
        Some(("approval.mode".to_owned(), "manual".to_owned(), WriteScope::Project))
    );
}

#[test]
fn auto_requires_a_configured_reviewer_model() {
    let mut state = common::test_state();
    state.mode = "allow_edits".to_owned();
    state.reviewer_model_configured = false;
    let effects = cycle(&mut state);
    assert!(mode_write(&effects).is_none());
    assert_eq!(state.mode, "allow_edits");
    assert_eq!(
        state.status_message.as_deref(),
        Some("auto needs a reviewer model; set approval.reviewer.model with /config")
    );
}

#[test]
fn the_mode_write_lands_in_project_config_and_the_global_fallback_applies() {
    let root = std::env::temp_dir().join(format!(
        "lh-mode-cycle-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).unwrap();
    lh_core::ensure_state_tree(&root).unwrap();
    let home = root.join("home");
    std::fs::create_dir_all(&home).unwrap();

    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let mut writer = bootstrap::open_configuration_writer(
            bootstrap::open_project_database(&root),
            bootstrap::open_user_database(&home),
            Vec::new(),
        )
        .await
        .unwrap();

        writer
            .set("approval.mode", "allow_edits", WriteScope::Global, lh_core::TimestampMs(1))
            .await
            .unwrap();
        assert_eq!(
            ApprovalModeKey::resolve(writer.configuration()),
            ApprovalMode::AllowEdits
        );

        let mut state = common::test_state();
        ready_for_auto(&mut state);
        state.mode = ApprovalModeKey::resolve(writer.configuration()).as_str().to_owned();
        let effects = cycle(&mut state);
        let (key, value, scope) = mode_write(&effects).expect("a mode write");
        writer.set(&key, &value, scope, lh_core::TimestampMs(2)).await.unwrap();
        assert_eq!(
            ApprovalModeKey::resolve(writer.configuration()),
            ApprovalMode::Auto
        );
        assert_eq!(
            writer.configuration().source("approval.mode"),
            Some(WriteScope::Project)
        );

        writer.reset("approval.mode", WriteScope::Project).await.unwrap();
        assert_eq!(
            ApprovalModeKey::resolve(writer.configuration()),
            ApprovalMode::AllowEdits
        );
    });
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_header_and_status_line_show_the_active_mode() {
    let mut state = common::test_state();
    state.mode = "allow_edits".to_owned();
    let backend = TestBackend::new(120, 40);
    let mut terminal = Terminal::new(backend).unwrap();
    let mut cache = RenderCache::new();
    terminal.draw(|frame| draw(frame, &state, &mut cache)).unwrap();
    let buffer = terminal.backend().buffer();
    let mut text = String::new();
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            text.push_str(buffer[(x, y)].symbol());
        }
        text.push('\n');
    }
    let header = text.lines().next().unwrap();
    assert!(header.contains("allow_edits"), "header: {header}");
    assert!(text.contains("allow_edits"), "status line: {text}");
}