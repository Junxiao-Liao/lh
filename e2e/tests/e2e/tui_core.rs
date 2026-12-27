mod composer;
mod config_extension_drawer;
mod config_extensions;
mod config_mcp_servers;
mod config_overlay;
mod config_reload;
mod config_split;
mod config_storage_limits;
mod fork_clone;
mod keys;
mod live_ux;
mod login_and_setup;
mod models;
mod selection;
mod smoke;
mod streaming;
mod tree;
mod visible_selection;

use std::path::{Path, PathBuf};
use std::time::Duration;

use lh_e2e::fixtures::TestFixture;
use lh_e2e::pty::{Pty, submit_prompt, wait_for, wait_for_screen};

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

pub(crate) fn rewind_to_alpha(pty: &mut Pty) {
    pty.write("/tree\r").unwrap();
    wait_for_screen(
        pty,
        |screen| screen.contains("lh › tree") && screen.contains("BETA_REPLY"),
        "tree overlay before rewind",
    );
    pty.write("\x1b[A\x1b[A\r").unwrap();
    wait_for_screen(
        pty,
        |screen| {
            !screen.contains("lh › tree")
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
    wait_for(pty, "API format")
}

pub(crate) fn focused_x(screen: &str) -> usize {
    lh_e2e::pty::focused_pane_column(screen)
        .unwrap_or_else(|| panic!("no pane has the focus border: {screen:?}"))
}
