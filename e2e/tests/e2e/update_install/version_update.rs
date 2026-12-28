use lh_e2e::failure_details::ShownCommand;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    process::Output,
};

use super::{UpdateFixture, build_archive, current_asset_name, sha256_hex, target_binary_name};

#[test]
fn version_flag_reports_semver_and_variant() {
    let variant = lh_e2e::current_variant();
    for flag in ["--version", "-V"] {
        let out = std::process::Command::new(lh_e2e::lh_bin())
            .arg(flag)
            .shown_output()
            .unwrap();
        assert!(out.status.success());
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains(&lh_e2e::lh_version()) && stdout.contains(variant),
            "unexpected version output for {flag}: {stdout}"
        );
    }
}

fn build_self_update_routes(
    asset: &str,
    archive: &[u8],
    good_sha: &str,
) -> HashMap<String, (u16, Vec<u8>)> {
    let bad_sha = "0".repeat(64);
    let mut routes = HashMap::new();
    routes.insert(
        "/api".to_owned(),
        (
            200,
            br#"[
                {"tag_name":"9.9.10-draft","draft":true,"published_at":"2026-11-30T00:00:00Z"},
                {"tag_name":"0.0.1-rc2","draft":false,"published_at":"2026-11-28T00:00:00Z"},
                {"tag_name":"9.9.9","draft":false,"published_at":"2026-11-29T01:00:00Z"},
                {"tag_name":"9.9.8","draft":false,"published_at":"2026-11-29T00:30:00Z"}
            ]"#
            .to_vec(),
        ),
    );
    routes.insert(
        "/api/tags/9.9.8-badsum".to_owned(),
        (200, br#"{"tag_name":"9.9.8-badsum"}"#.to_vec()),
    );
    routes.insert(
        "/api/tags/9.9.7-missing".to_owned(),
        (200, br#"{"tag_name":"9.9.7-missing"}"#.to_vec()),
    );
    routes.insert(
        "/dl/9.9.9/SHA256SUMS.txt".to_owned(),
        (200, format!("{good_sha}  {asset}\n").into_bytes()),
    );
    routes.insert(format!("/dl/9.9.9/{asset}"), (200, archive.to_vec()));
    routes.insert(
        "/dl/9.9.8-badsum/SHA256SUMS.txt".to_owned(),
        (200, format!("{bad_sha}  {asset}\n").into_bytes()),
    );
    routes.insert(format!("/dl/9.9.8-badsum/{asset}"), (200, archive.to_vec()));
    routes.insert(
        "/dl/9.9.7-missing/SHA256SUMS.txt".to_owned(),
        (200, format!("{good_sha}  {asset}\n").into_bytes()),
    );
    routes
}

fn assert_applied_update_output(applied: &Output, variant: &str) {
    assert!(
        applied.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&applied.stderr)
    );
    let applied_out = String::from_utf8_lossy(&applied.stdout);
    let applied_err = String::from_utf8_lossy(&applied.stderr);
    assert!(applied_out.contains("9.9.9") && applied_out.contains(variant));
    for stage in ["[1/5]", "[2/5]", "[3/5]", "[4/5]", "[5/5]"] {
        assert!(
            applied_err.contains(stage),
            "missing {stage}:\n{applied_err}"
        );
    }
    assert!(
        !applied_err.contains('\r'),
        "non-TTY update emitted CR:\n{applied_err}"
    );
}

fn verify_uninstall_and_purge(
    run: &impl Fn(&[&str]) -> Output,
    fixture: &UpdateFixture,
    target_bin: &Path,
    state_files: &[PathBuf],
) {
    let uninstalled = run(&["uninstall"]);
    assert!(
        uninstalled.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&uninstalled.stderr)
    );
    assert!(!target_bin.exists());
    fixture.assert_user_state_preserved(&state_files[..2]);
    assert!(!state_files[2].exists());

    fs::write(target_bin, b"reinstalled-lh-binary").unwrap();
    let purged = run(&["uninstall", "--yes", "--remove-data"]);
    assert!(
        purged.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&purged.stderr)
    );
    assert!(!target_bin.exists());
    assert!(!fixture.roots().data_dir().exists());
}

#[test]
fn update_checks_replaces_preserves_state_and_refuses_bad_checksums_and_downloads() {
    let fixture = UpdateFixture::new("self-update");
    let state_files = fixture.seed_user_state();
    let target_bin = fixture.bin_dir.join(target_binary_name());
    fs::write(&target_bin, b"original-lh-binary").unwrap();

    let asset = current_asset_name();
    let new_payload = b"updated-lh-binary-v9.9.9";
    let archive = build_archive(new_payload, &fixture.base);
    let good_sha = sha256_hex(&archive);
    let routes = build_self_update_routes(&asset, &archive, &good_sha);
    let server = lh_e2e::mock_llm::StaticReleaseServer::start(routes);
    let api_url = format!("{}/api", server.base_url());
    let dl_url = format!("{}/dl", server.base_url());
    let variant = lh_e2e::current_variant();

    let run = |args: &[&str]| {
        fixture
            .command(args)
            .env("LH_RELEASE_API_URL", &api_url)
            .env("LH_RELEASE_DOWNLOAD_URL", &dl_url)
            .env("LH_UPDATE_TARGET_BIN", &target_bin)
            .shown_output()
            .unwrap()
    };

    let check = run(&["update", "--check"]);
    assert!(
        check.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&check.stderr)
    );
    let check_out = String::from_utf8_lossy(&check.stdout);
    assert!(check_out.contains("9.9.9") && check_out.contains(variant));
    assert_eq!(fs::read(&target_bin).unwrap(), b"original-lh-binary");

    let bad_sum = run(&["update", "--version", "9.9.8-badsum"]);
    assert!(!bad_sum.status.success());
    assert!(String::from_utf8_lossy(&bad_sum.stderr).contains("checksum mismatch"));
    assert_eq!(fs::read(&target_bin).unwrap(), b"original-lh-binary");

    let missing_dl = run(&["update", "--version", "9.9.7-missing"]);
    assert!(!missing_dl.status.success());
    assert_eq!(fs::read(&target_bin).unwrap(), b"original-lh-binary");

    let applied = run(&["update"]);
    assert_applied_update_output(&applied, variant);
    assert_eq!(fs::read(&target_bin).unwrap(), new_payload);
    fixture.assert_user_state_preserved(&state_files);

    verify_uninstall_and_purge(&run, &fixture, &target_bin, &state_files);
}

#[test]
fn a_failed_check_names_the_address_once_and_the_reason() {
    let fixture = UpdateFixture::new("failed-check");
    let api_url = "http://127.0.0.1:9/api";
    let failed = fixture
        .command(&["update", "--check"])
        .env("LH_RELEASE_API_URL", api_url)
        .shown_output()
        .unwrap();
    let message = String::from_utf8_lossy(&failed.stderr);
    assert!(!failed.status.success());
    assert_eq!(message.matches(api_url).count(), 1, "{message}");
    assert!(message.contains("refused"), "{message}");
}
