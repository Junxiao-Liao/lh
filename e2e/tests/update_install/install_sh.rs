#[cfg(unix)]
use std::{collections::HashMap, fs, path::Path, process::Command};

#[cfg(unix)]
use super::{UpdateFixture, build_archive, sha256_hex};

#[cfg(unix)]
#[test]
fn shell_installer_verifies_checksums_and_preserves_state_without_toolchain() {
    let fixture = UpdateFixture::new("install-sh");
    let state_files = fixture.seed_user_state();
    let install_script = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("scripts/install/install.sh");
    assert!(install_script.is_file());

    let asset = if cfg!(target_os = "linux") {
        "lh-slim-x86_64-unknown-linux-gnu.tar.gz"
    } else {
        "lh-slim-aarch64-apple-darwin.tar.gz"
    };
    let v1_payload = b"#!/bin/sh\necho lh-v1\n";
    let v2_payload = b"#!/bin/sh\necho lh-v2\n";
    let v1_archive = build_archive(v1_payload, &fixture.base);
    let v2_archive = build_archive(v2_payload, &fixture.base);
    let v1_sha = sha256_hex(&v1_archive);
    let v2_sha = sha256_hex(&v2_archive);
    let bad_sha = "f".repeat(64);

    let mut routes = HashMap::new();
    routes.insert(
        "/api/latest".to_owned(),
        (200, br#"{"tag_name":"0.0.1-rc2"}"#.to_vec()),
    );
    routes.insert(
        "/dl/0.0.1-rc1/SHA256SUMS.txt".to_owned(),
        (200, format!("{v1_sha}  {asset}\n").into_bytes()),
    );
    routes.insert(format!("/dl/0.0.1-rc1/{asset}"), (200, v1_archive));
    routes.insert(
        "/dl/0.0.1-rc2/SHA256SUMS.txt".to_owned(),
        (200, format!("{v2_sha}  {asset}\n").into_bytes()),
    );
    routes.insert(format!("/dl/0.0.1-rc2/{asset}"), (200, v2_archive.clone()));
    routes.insert(
        "/dl/0.0.1-bad/SHA256SUMS.txt".to_owned(),
        (200, format!("{bad_sha}  {asset}\n").into_bytes()),
    );
    routes.insert(format!("/dl/0.0.1-bad/{asset}"), (200, v2_archive));

    let server = lh_e2e::mock_llm::StaticReleaseServer::start(routes);
    let api_url = format!("{}/api", server.base_url());
    let dl_url = format!("{}/dl", server.base_url());
    let minimal_path = "/usr/bin:/bin";
    let dir_str = fixture.bin_dir.to_str().unwrap();

    let run_installer = |home: &Path, args: &[&str], api: &str| {
        Command::new("sh")
            .arg(&install_script)
            .args(args)
            .env_clear()
            .env("PATH", minimal_path)
            .env("HOME", home)
            .env("SHELL", "/bin/sh")
            .env("LH_NON_INTERACTIVE", "1")
            .env("LH_RELEASE_API_URL", api)
            .env("LH_RELEASE_DOWNLOAD_URL", &dl_url)
            .output()
            .unwrap()
    };

    let first = run_installer(
        &fixture.home,
        &[
            "--variant",
            "slim",
            "--version",
            "0.0.1-rc1",
            "--dir",
            dir_str,
        ],
        &api_url,
    );
    assert!(
        first.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&first.stderr)
    );
    let installed_bin = fixture.bin_dir.join("lh");
    assert_eq!(fs::read(&installed_bin).unwrap(), v1_payload);
    let first_stdout = String::from_utf8_lossy(&first.stdout);
    assert!(first_stdout.contains(installed_bin.to_str().unwrap()));

    let bad = run_installer(
        &fixture.home,
        &[
            "--variant",
            "slim",
            "--version",
            "0.0.1-bad",
            "--dir",
            dir_str,
        ],
        &api_url,
    );
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("checksum mismatch"));
    assert_eq!(fs::read(&installed_bin).unwrap(), v1_payload);

    let upgraded = run_installer(
        &fixture.home,
        &["--variant", "slim", "--dir", dir_str],
        &api_url,
    );
    assert!(
        upgraded.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&upgraded.stderr)
    );
    assert_eq!(fs::read(&installed_bin).unwrap(), v2_payload);
    fixture.assert_user_state_preserved(&state_files);

    let traversal = run_installer(
        &fixture.home,
        &[
            "--variant",
            "slim",
            "--version",
            "../evil",
            "--dir",
            dir_str,
        ],
        &api_url,
    );
    assert!(!traversal.status.success());
    assert!(String::from_utf8_lossy(&traversal.stderr).contains("invalid release tag"));

    let insecure = run_installer(
        &fixture.home,
        &["--variant", "slim", "--dir", dir_str],
        "http://example.com/api",
    );
    assert!(!insecure.status.success());
    assert!(String::from_utf8_lossy(&insecure.stderr).contains("HTTPS is required"));

    let no_modify_home = fixture.base.join("home-no-modify");
    fs::create_dir_all(&no_modify_home).unwrap();
    let no_modify = run_installer(
        &no_modify_home,
        &[
            "--variant",
            "slim",
            "--version",
            "0.0.1-rc1",
            "--dir",
            dir_str,
            "--no-modify-path",
        ],
        &api_url,
    );
    assert!(no_modify.status.success());
    assert!(!no_modify_home.join(".profile").exists());

    let quoted_home = fixture.base.join("home-quoted");
    let quoted_bin = fixture.base.join("bin'quoted");
    fs::create_dir_all(&quoted_home).unwrap();
    let modify = run_installer(
        &quoted_home,
        &[
            "--variant",
            "slim",
            "--version",
            "0.0.1-rc1",
            "--dir",
            quoted_bin.to_str().unwrap(),
            "--modify-path",
        ],
        &api_url,
    );
    assert!(modify.status.success());
    let profile_text = fs::read_to_string(quoted_home.join(".profile")).unwrap();
    assert!(profile_text.contains("# >>> lh path >>>"));
    assert!(profile_text.contains("bin'\\''quoted"));
    let sourced = Command::new("sh")
        .args(["-c", ". \"$HOME/.profile\" && command -v lh"])
        .env_clear()
        .env("PATH", minimal_path)
        .env("HOME", &quoted_home)
        .output()
        .unwrap();
    assert!(sourced.status.success());
    assert_eq!(
        String::from_utf8_lossy(&sourced.stdout).trim(),
        quoted_bin.join("lh").to_str().unwrap()
    );
}
