use std::collections::HashMap;
use std::fs;
use std::time::Duration;

use lh_e2e::fixtures::{isolated_env_pairs, isolated_env_removals};
use lh_e2e::pty::{Pty, SpawnOptions};

use super::{UpdateFixture, build_archive, current_asset_name, sha256_hex, target_binary_name};

#[test]
fn cli_progress_respects_no_color_and_pipe_fallbacks_and_completes_cleanly_in_pty() {
    let fixture = UpdateFixture::new("cli-progress");
    let target_bin = fixture.bin_dir.join(target_binary_name());
    fs::write(&target_bin, b"original-lh-binary").unwrap();
    let asset = current_asset_name();
    let payload = b"updated-lh-binary-progress";
    let archive = build_archive(payload, &fixture.base);
    let sha = sha256_hex(&archive);
    let mut routes = HashMap::new();
    routes.insert(
        "/api".to_owned(),
        (
            200,
            br#"[{"tag_name":"9.9.9","draft":false,"published_at":"2026-11-29T01:00:00Z"}]"#
                .to_vec(),
        ),
    );
    routes.insert(
        "/dl/9.9.9/SHA256SUMS.txt".to_owned(),
        (200, format!("{sha}  {asset}\n").into_bytes()),
    );
    routes.insert(format!("/dl/9.9.9/{asset}"), (200, archive));
    let server = lh_e2e::mock_llm::StaticReleaseServer::start(routes);
    let api_url = format!("{}/api", server.base_url());
    let dl_url = format!("{}/dl", server.base_url());

    let no_color = fixture
        .command(&["update"])
        .env("NO_COLOR", "1")
        .env("LH_RELEASE_API_URL", &api_url)
        .env("LH_RELEASE_DOWNLOAD_URL", &dl_url)
        .env("LH_UPDATE_TARGET_BIN", &target_bin)
        .output()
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
    let total_stages = if cfg!(feature = "bundled") { 6 } else { 5 };
    assert!(
        err.contains(&format!("[1/{total_stages}]"))
            && err.contains(&format!("[5/{total_stages}]")),
        "missing expected stage lines: {err:?}"
    );

    let sandbox_out = fixture
        .command(&["sandbox", "setup"])
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    assert!(sandbox_out.status.success() || cfg!(feature = "bundled"));

    let owned = isolated_env_pairs(&fixture.home);
    let mut envs: Vec<(&str, &str)> = owned.iter().map(|(k, v)| (*k, v.as_str())).collect();
    envs.push(("TERM", "xterm-256color"));
    envs.push(("LH_RELEASE_API_URL", &api_url));
    envs.push(("LH_RELEASE_DOWNLOAD_URL", &dl_url));
    let target_str = target_bin.to_str().unwrap();
    envs.push(("LH_UPDATE_TARGET_BIN", target_str));
    let mut pty = Pty::spawn_with_options(
        lh_e2e::lh_bin(),
        &["install", "official"],
        &envs,
        &fixture.base,
        SpawnOptions {
            cols: 100,
            rows: 24,
            remove_envs: isolated_env_removals(),
            crash_log_path: Some(fixture.roots().crash_log()),
        },
    )
    .unwrap();
    let status = pty.wait_for_exit(Duration::from_secs(10)).unwrap();
    assert!(status.success(), "PTY install official failed: {status:?}");
    let screen = pty.screen_text();
    assert!(
        screen.contains("installed") || screen.contains("official"),
        "PTY screen: {screen:?}"
    );
}
