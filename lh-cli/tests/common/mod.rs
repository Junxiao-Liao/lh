#![allow(clippy::unwrap_used, clippy::expect_used)]
#![allow(dead_code)]

#[cfg(unix)]
pub mod pty;

use std::collections::HashMap;

use lh_cli::app::state::{AppState, Focus, SessionState};
use lh_cli::config::ScopePolicy;
use lh_cli::keymap::Keymap;
use lh_cli::sessions::Tabs;
use lh_cli::theme::builtin;

pub fn test_state() -> AppState {
    let mut tabs = Tabs::new();
    tabs.open("test", "test session");
    let mut sessions = HashMap::new();
    sessions.insert("test".to_owned(), SessionState::new("test", "stub/model"));
    AppState {
        tabs,
        sessions,
        overlay: None,
        focus: Focus::Composer,
        footer: lh_cli::tasks::FooterState::new(),
        theme: builtin("dark").unwrap(),
        keymap: Keymap::defaults(),
        notifications_enabled: false,
        terminal_focused: true,
        width: 80,
        height: 24,
        running: true,
        status_message: None,
        last_notification_ms: None,
        scope_policy: ScopePolicy::new(),
        mode: "manual".to_owned(),
        study: lh_cli::modes::StudyPhase::Idle,
        auto_study: lh_core::AutoStudy::Ask,
        reviewer_model_configured: false,
        workspace_name: "workspace".to_owned(),
        providers: Vec::new(),
        current_provider: "stub".to_owned(),
        workspace_root: std::env::temp_dir(),
    }
}