#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[path = "tui_core/composer.rs"]
mod composer;
#[path = "tui_core/config_extension_drawer.rs"]
mod config_extension_drawer;
#[path = "tui_core/config_extensions.rs"]
mod config_extensions;
#[path = "tui_core/config_mcp_servers.rs"]
mod config_mcp_servers;
#[path = "tui_core/config_overlay.rs"]
mod config_overlay;
#[path = "tui_core/config_reload.rs"]
mod config_reload;
#[path = "tui_core/config_split.rs"]
mod config_split;
#[path = "tui_core/config_storage_limits.rs"]
mod config_storage_limits;
#[path = "tui_core/fork_clone.rs"]
mod fork_clone;
#[path = "tui_core/keys.rs"]
mod keys;
#[path = "tui_core/live_ux.rs"]
mod live_ux;
#[path = "tui_core/login_and_setup.rs"]
mod login_and_setup;
#[path = "tui_core/models.rs"]
mod models;
#[path = "tui_core/selection.rs"]
mod selection;
#[path = "tui_core/smoke.rs"]
mod smoke;
#[path = "tui_core/streaming.rs"]
mod streaming;
#[path = "tui_core/tree.rs"]
mod tree;
#[path = "tui_core/visible_selection.rs"]
mod visible_selection;

use std::path::{Path, PathBuf};
use std::time::Duration;

use lh_e2e::fixtures::TestFixture;
use lh_e2e::pty::{Pty, status_line, wait_for, wait_for_screen};

pub(crate) fn configured_fixture(tag: &str) -> TestFixture {
    let fixture = TestFixture::new(tag);
    fixture.configured_mock();
    fixture
}

pub(crate) fn dismiss_setup(pty: &mut Pty) -> String {
    pty.write("\x1b").unwrap();
    let confirm = wait_for(pty, "Quit setup?");
    assert!(confirm.contains("[ Stay in setup ]"));
    assert!(confirm.contains("[ Exit anyway ]"));
    pty.write("\x1b[C\r").unwrap();
    wait_for(pty, "/model")
}

pub(crate) fn clear_composer(pty: &mut Pty) {
    pty.write(&"\x7f".repeat(120)).unwrap();
}

pub(crate) fn submit_prompt(pty: &mut Pty, prompt: &str, reply: &str) {
    pty.write(&format!("{prompt}\r")).unwrap();
    wait_for_screen(
        pty,
        |screen| screen.contains(reply) && !status_line(screen).contains("running"),
        "prompt reply",
    );
}

pub(crate) fn rewind_to_alpha(pty: &mut Pty) {
    pty.write("/tree\r").unwrap();
    wait_for_screen(
        pty,
        |screen| screen.contains("Conversation Tree") && screen.contains("BETA_REPLY"),
        "tree overlay before rewind",
    );
    pty.write("\x1b[A\x1b[A\r").unwrap();
    wait_for_screen(
        pty,
        |screen| {
            !screen.contains("Conversation Tree")
                && screen.contains("ALPHA_REPLY")
                && !screen.contains("BETA_REPLY")
        },
        "rewind to ALPHA_REPLY",
    );
}

pub(crate) fn create_branching_conversation(pty: &mut Pty) {
    submit_prompt(pty, "FIRST_PROMPT", "ALPHA_REPLY");
    submit_prompt(pty, "SECOND_PROMPT", "BETA_REPLY");
    rewind_to_alpha(pty);
    submit_prompt(pty, "GAMMA_PROMPT", "GAMMA_REPLY");
}

pub(crate) fn transcript_export_path(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("lh-transcript-") && name.ends_with(".md"))
        })
}

pub(crate) fn wait_for_exported_transcript(pty: &mut Pty, dir: &Path) -> PathBuf {
    pty.wait_for_condition(
        |_| transcript_export_path(dir).is_some(),
        "export creates a Markdown transcript file",
        Duration::from_secs(4),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    transcript_export_path(dir).expect("export path after positive wait")
}

pub(crate) fn spawn_reply_session(
    tag: &str,
    reply: &str,
    cols: u16,
    rows: u16,
) -> (TestFixture, lh_e2e::mock_llm::MockChatServer, Pty) {
    let fixture = TestFixture::new(tag);
    let server = lh_e2e::mock_llm::MockChatServer::start(vec![reply]);
    fixture.configured_mock_server(&server.base_url());
    let pty = fixture.spawn_tui_with_args(&["show the copy fixture"], &[], cols, rows);
    (fixture, server, pty)
}

pub(crate) fn open_config(pty: &mut Pty) -> String {
    pty.write("/config\r").unwrap();
    wait_for(pty, "Model & Effort Cascade")
}

pub(crate) fn active_x(screen: &str) -> usize {
    lh_e2e::pty::text_position(screen, "● active").map_or_else(
        || panic!("missing active pane marker: {screen:?}"),
        |(x, _)| x,
    )
}
