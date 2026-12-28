use lh_e2e::failure_details::ShownCommand;
use std::collections::HashMap;
use std::fs;
use std::time::Duration;

use lh_e2e::mock_llm::StaticReleaseServer;
#[cfg(unix)]
use lh_e2e::pty::Pty;

#[cfg(unix)]
use super::assert_no_live_line;
use super::{UpdateFixture, build_archive, current_asset_name, sha256_hex, target_binary_name};

const UPDATE_STAGES: usize = if cfg!(feature = "bundled") { 6 } else { 5 };
const EXIT_TIMEOUT: Duration = Duration::from_secs(15);

fn start_release_server(fixture: &UpdateFixture, payload: &[u8]) -> StaticReleaseServer {
    let asset = current_asset_name();
    let archive = build_archive(payload, &fixture.base);
    let sha = sha256_hex(&archive);
    StaticReleaseServer::start(HashMap::from([
        (
            "/api".to_owned(),
            (
                200,
                br#"[{"tag_name":"9.9.9","draft":false,"published_at":"2026-11-29T01:00:00Z"}]"#
                    .to_vec(),
            ),
        ),
        (
            "/dl/9.9.9/SHA256SUMS.txt".to_owned(),
            (200, format!("{sha}  {asset}\n").into_bytes()),
        ),
        (format!("/dl/9.9.9/{asset}"), (200, archive)),
    ]))
}

#[cfg(unix)]
fn finished_screen(pty: &mut Pty) -> String {
    let status = pty.wait_for_exit(EXIT_TIMEOUT).unwrap();
    let screen = pty.screen_text();
    assert!(status.success(), "{status:?}: {screen}");
    assert_no_live_line(&screen);
    screen
}

fn assert_stage_lines(text: &str, total: usize, mark: &str, labels: &[&str]) {
    let stage_lines: Vec<&str> = text.lines().filter(|line| line.starts_with('[')).collect();
    let expected: Vec<String> = labels
        .iter()
        .enumerate()
        .map(|(index, label)| format!("[{}/{total}] {mark}{label}", index + 1))
        .collect();
    assert_eq!(stage_lines.len(), expected.len(), "{text}");
    for (line, start) in stage_lines.iter().zip(&expected) {
        assert!(line.starts_with(start), "expected {start:?} in:\n{text}");
    }
}

fn seed_directories_to_purge(fixture: &UpdateFixture) {
    fixture.seed_user_state();
    fs::write(
        fixture.bin_dir.join(target_binary_name()),
        b"original-lh-binary",
    )
    .unwrap();
}

#[test]
fn cli_progress_respects_no_color_and_pipe_fallbacks_and_completes_cleanly_in_pty() {
    let fixture = UpdateFixture::new("cli-progress");
    let target_bin = fixture.bin_dir.join(target_binary_name());
    fs::write(&target_bin, b"original-lh-binary").unwrap();
    let server = start_release_server(&fixture, b"updated-lh-binary-progress");

    let no_color = fixture
        .command(&["update"])
        .env("NO_COLOR", "1")
        .env("LH_RELEASE_API_URL", format!("{}/api", server.base_url()))
        .env(
            "LH_RELEASE_DOWNLOAD_URL",
            format!("{}/dl", server.base_url()),
        )
        .env("LH_UPDATE_TARGET_BIN", &target_bin)
        .shown_output()
        .unwrap();
    assert!(
        no_color.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&no_color.stderr)
    );
    let err = String::from_utf8_lossy(&no_color.stderr);
    assert!(
        !err.contains('\r') && !err.contains('\x1b'),
        "NO_COLOR update leaked CR/ANSI: {err:?}"
    );
    assert!(
        err.contains(&format!("[1/{UPDATE_STAGES}]"))
            && err.contains(&format!("[5/{UPDATE_STAGES}]")),
        "missing expected stage lines: {err:?}"
    );

    let sandbox_out = fixture
        .command(&["sandbox", "setup"])
        .env("NO_COLOR", "1")
        .shown_output()
        .unwrap();
    assert!(sandbox_out.status.success() || cfg!(feature = "bundled"));

    let mut pty = fixture.spawn_in_terminal(100, &["install", "official"], &[]);
    let status = pty.wait_for_exit(EXIT_TIMEOUT).unwrap();
    assert!(status.success(), "PTY install official failed: {status:?}");
    let screen = pty.screen_text();
    assert!(
        screen.contains("installed") || screen.contains("official"),
        "PTY screen: {screen:?}"
    );
}

#[cfg(unix)]
#[test]
fn update_in_a_terminal_draws_a_percentage_and_leaves_a_check_mark_for_every_stage() {
    let fixture = UpdateFixture::new("update-progress");
    let target_bin = fixture.bin_dir.join(target_binary_name());
    fs::write(&target_bin, b"original-lh-binary").unwrap();
    let payload = b"#!/bin/sh\nexit 0\n";
    let server = start_release_server(&fixture, payload);
    let mut pty = fixture.spawn_in_terminal(
        100,
        &["update"],
        &[
            ("LH_RELEASE_API_URL", &format!("{}/api", server.base_url())),
            (
                "LH_RELEASE_DOWNLOAD_URL",
                &format!("{}/dl", server.base_url()),
            ),
            ("LH_UPDATE_TARGET_BIN", target_bin.to_str().unwrap()),
            ("LH_SKIP_SANDBOX_SETUP", "1"),
        ],
    );
    let drawn = pty
        .read_until("Refreshed official extensions", EXIT_TIMEOUT)
        .unwrap();
    assert!(drawn.contains("100%"), "{drawn:?}");

    let screen = finished_screen(&mut pty);
    let downloaded = format!("Downloaded lh 9.9.9 ({}, ", lh_e2e::current_variant());
    assert_stage_lines(
        &screen,
        UPDATE_STAGES,
        "✓ ",
        &[
            "Checked release 9.9.9",
            &downloaded,
            "Verified SHA-256 checksum",
            "Replaced binary",
            "Refreshed official extensions",
        ],
    );
    assert_eq!(fs::read(&target_bin).unwrap(), payload);
}

#[cfg(unix)]
#[test]
fn uninstall_in_a_terminal_draws_a_percentage_and_leaves_a_check_mark_for_every_stage() {
    let fixture = UpdateFixture::new("uninstall-progress");
    seed_directories_to_purge(&fixture);
    let target_bin = fixture.bin_dir.join(target_binary_name());
    let mut pty = fixture.spawn_in_terminal(
        100,
        &["uninstall", "--yes", "--remove-data"],
        &[("LH_UPDATE_TARGET_BIN", target_bin.to_str().unwrap())],
    );
    let drawn = pty.read_until("Uninstall complete", EXIT_TIMEOUT).unwrap();
    assert!(drawn.contains("100%"), "{drawn:?}");
    assert_stage_lines(
        &finished_screen(&mut pty),
        4,
        "✓ ",
        &[
            "Removed binary",
            "Removed cache directory",
            "Removed data, config, and state directories",
            "Uninstall complete",
        ],
    );
}

#[test]
fn piped_uninstall_prints_one_plain_line_for_every_stage() {
    let fixture = UpdateFixture::new("uninstall-piped");
    seed_directories_to_purge(&fixture);
    let output = fixture
        .command(&["uninstall", "--yes", "--remove-data"])
        .env(
            "LH_UPDATE_TARGET_BIN",
            fixture.bin_dir.join(target_binary_name()),
        )
        .shown_output()
        .unwrap();
    let error_output = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{error_output}");
    assert!(!error_output.contains(['\r', '\x1b']), "{error_output:?}");
    assert_stage_lines(
        &error_output,
        4,
        "",
        &[
            "Removing binary",
            "Removing cache directory",
            "Removing data, config, and state directories",
            "Uninstall complete",
        ],
    );
}
