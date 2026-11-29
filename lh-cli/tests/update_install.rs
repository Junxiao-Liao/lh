#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

use sha2::{Digest, Sha256};

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

struct UpdateFixture {
    base: PathBuf,
    home: PathBuf,
    bin_dir: PathBuf,
}

impl UpdateFixture {
    fn new(tag: &str) -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!(
            "lh-update-e2e-{tag}-{}-{time}-{serial}",
            std::process::id()
        ));
        let home = base.join("home");
        let bin_dir = base.join("bin");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&bin_dir).unwrap();
        Self {
            base,
            home,
            bin_dir,
        }
    }

    fn seed_user_state(&self) -> Vec<PathBuf> {
        let data = self.home.join(".local").join("share").join("lh");
        let sandbox_cache = data.join("cache").join("sandbox");
        fs::create_dir_all(&sandbox_cache).unwrap();
        let files = vec![
            data.join("config.db"),
            data.join("auth.db"),
            sandbox_cache.join("guest-image.sentinel"),
        ];
        for file in &files {
            fs::write(file, b"preserve-me").unwrap();
        }
        files
    }

    fn assert_user_state_preserved(&self, files: &[PathBuf]) {
        for file in files {
            assert_eq!(
                fs::read(file).unwrap(),
                b"preserve-me",
                "user state file {} was altered or removed",
                file.display()
            );
        }
    }
}

impl Drop for UpdateFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

struct StubReleaseServer {
    base_url: String,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl StubReleaseServer {
    fn start(routes: HashMap<String, (u16, Vec<u8>)>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            while !stop_flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let mut request_buf = [0u8; 4096];
                        let n = stream.read(&mut request_buf).unwrap_or(0);
                        let request = String::from_utf8_lossy(&request_buf[..n]);
                        let path = request
                            .lines()
                            .next()
                            .and_then(|line| line.split_whitespace().nth(1))
                            .unwrap_or("/");
                        let (status, body) = routes
                            .get(path)
                            .cloned()
                            .unwrap_or_else(|| (404, b"not found".to_vec()));
                        let reason = match status {
                            200 => "OK",
                            404 => "Not Found",
                            _ => "Error",
                        };
                        let header = format!(
                            "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(header.as_bytes());
                        let _ = stream.write_all(&body);
                        let _ = stream.flush();
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(std::time::Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            base_url: format!("http://{addr}"),
            stop,
            handle: Some(handle),
        }
    }
}

impl Drop for StubReleaseServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn current_variant() -> &'static str {
    if cfg!(feature = "bundled") {
        "bundled"
    } else {
        "slim"
    }
}

fn current_asset_name() -> String {
    let variant = current_variant();
    if cfg!(target_os = "linux") {
        format!("lh-{variant}-x86_64-unknown-linux-gnu.tar.gz")
    } else if cfg!(target_os = "macos") {
        format!("lh-{variant}-aarch64-apple-darwin.tar.gz")
    } else if cfg!(target_os = "windows") {
        format!("lh-{variant}-x86_64-pc-windows-msvc.zip")
    } else {
        panic!("unsupported test platform")
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &byte in &digest {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn build_archive(payload: &[u8], _temp_dir: &Path) -> Vec<u8> {
    if cfg!(windows) {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        writer
            .start_file("lh.exe", zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(payload).unwrap();
        return writer.finish().unwrap().into_inner();
    }
    let mut tar_bytes = Vec::new();
    {
        let mut builder = tar::Builder::new(&mut tar_bytes);
        let mut header = tar::Header::new_gnu();
        header.set_size(payload.len() as u64);
        header.set_mode(0o755);
        header.set_cksum();
        builder.append_data(&mut header, "lh", payload).unwrap();
        builder.finish().unwrap();
    }
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(&tar_bytes).unwrap();
    encoder.finish().unwrap()
}

fn target_binary_name() -> &'static str {
    if cfg!(windows) { "lh.exe" } else { "lh" }
}

#[test]
fn version_flag_reports_semver_and_variant() {
    for flag in ["--version", "-V"] {
        let out = Command::new(env!("CARGO_BIN_EXE_lh"))
            .arg(flag)
            .output()
            .unwrap();
        assert!(out.status.success());
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains(env!("CARGO_PKG_VERSION")) && stdout.contains(current_variant()),
            "unexpected version output for {flag}: {stdout}"
        );
    }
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
    routes.insert(format!("/dl/9.9.9/{asset}"), (200, archive.clone()));
    routes.insert(
        "/dl/9.9.8-badsum/SHA256SUMS.txt".to_owned(),
        (200, format!("{bad_sha}  {asset}\n").into_bytes()),
    );
    routes.insert(format!("/dl/9.9.8-badsum/{asset}"), (200, archive));
    routes.insert(
        "/dl/9.9.7-missing/SHA256SUMS.txt".to_owned(),
        (200, format!("{good_sha}  {asset}\n").into_bytes()),
    );

    let server = StubReleaseServer::start(routes);
    let api_url = format!("{}/api", server.base_url);
    let dl_url = format!("{}/dl", server.base_url);

    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_lh"))
            .args(args)
            .env("HOME", &fixture.home)
            .env("LH_RELEASE_API_URL", &api_url)
            .env("LH_RELEASE_DOWNLOAD_URL", &dl_url)
            .env("LH_UPDATE_TARGET_BIN", &target_bin)
            .output()
            .unwrap()
    };

    let check = run(&["update", "--check"]);
    assert!(
        check.status.success(),
        "update --check failed: {}",
        String::from_utf8_lossy(&check.stderr)
    );
    let check_out = String::from_utf8_lossy(&check.stdout);
    assert!(check_out.contains("9.9.9") && check_out.contains(current_variant()));
    assert_eq!(fs::read(&target_bin).unwrap(), b"original-lh-binary");

    let bad_sum = run(&["update", "--version", "9.9.8-badsum"]);
    assert!(!bad_sum.status.success());
    assert!(
        String::from_utf8_lossy(&bad_sum.stderr).contains("checksum mismatch"),
        "expected checksum mismatch stderr, got: {}",
        String::from_utf8_lossy(&bad_sum.stderr)
    );
    assert_eq!(fs::read(&target_bin).unwrap(), b"original-lh-binary");

    let missing_dl = run(&["update", "--version", "9.9.7-missing"]);
    assert!(!missing_dl.status.success());
    assert_eq!(fs::read(&target_bin).unwrap(), b"original-lh-binary");

    let applied = run(&["update"]);
    assert!(
        applied.status.success(),
        "update failed: {}",
        String::from_utf8_lossy(&applied.stderr)
    );
    let applied_out = String::from_utf8_lossy(&applied.stdout);
    let applied_err = String::from_utf8_lossy(&applied.stderr);
    assert!(applied_out.contains("9.9.9") && applied_out.contains(current_variant()));
    for stage in ["[1/5]", "[2/5]", "[3/5]", "[4/5]", "[5/5]"] {
        assert!(
            applied_err.contains(stage),
            "expected {stage} stage on update stderr, got:\n{applied_err}"
        );
    }
    assert!(
        !applied_err.contains('\r'),
        "non-TTY update stderr must not emit carriage-return progress redraws:\n{applied_err}"
    );
    assert_eq!(fs::read(&target_bin).unwrap(), new_payload);
    fixture.assert_user_state_preserved(&state_files);

    let uninstalled = run(&["uninstall"]);
    assert!(
        uninstalled.status.success(),
        "uninstall failed: {}",
        String::from_utf8_lossy(&uninstalled.stderr)
    );
    assert!(!target_bin.exists());
    fixture.assert_user_state_preserved(&state_files);

    fs::write(&target_bin, b"reinstalled-lh-binary").unwrap();
    let purged = run(&["uninstall", "--yes", "--remove-data"]);
    assert!(
        purged.status.success(),
        "uninstall --remove-data failed: {}",
        String::from_utf8_lossy(&purged.stderr)
    );
    assert!(!target_bin.exists());
    assert!(!lh_core::user_data_directory(&fixture.home).exists());
}

#[cfg(unix)]
#[test]
fn shell_installer_verifies_checksums_and_preserves_state_without_toolchain() {
    let fixture = UpdateFixture::new("install-sh");
    let state_files = fixture.seed_user_state();
    let install_script = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("scripts")
        .join("install")
        .join("install.sh");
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

    let server = StubReleaseServer::start(routes);
    let api_url = format!("{}/api", server.base_url);
    let dl_url = format!("{}/dl", server.base_url);
    let minimal_path = "/usr/bin:/bin";

    let run_installer = |args: &[&str]| {
        Command::new("sh")
            .arg(&install_script)
            .args(args)
            .env_clear()
            .env("PATH", minimal_path)
            .env("HOME", &fixture.home)
            .env("LH_NON_INTERACTIVE", "1")
            .env("LH_RELEASE_API_URL", &api_url)
            .env("LH_RELEASE_DOWNLOAD_URL", &dl_url)
            .output()
            .unwrap()
    };

    let dir_str = fixture.bin_dir.to_str().unwrap();
    let first = run_installer(&["--variant", "slim", "--version", "0.0.1-rc1", "--dir", dir_str]);
    assert!(
        first.status.success(),
        "install.sh v1 failed: stdout={} stderr={}",
        String::from_utf8_lossy(&first.stdout),
        String::from_utf8_lossy(&first.stderr)
    );
    let installed_bin = fixture.bin_dir.join("lh");
    assert_eq!(fs::read(&installed_bin).unwrap(), v1_payload);
    let first_stdout = String::from_utf8_lossy(&first.stdout);
    assert!(first_stdout.contains(installed_bin.to_str().unwrap()));
    assert!(first_stdout.contains(".local/share/lh"));

    let bad = run_installer(&["--variant", "slim", "--version", "0.0.1-bad", "--dir", dir_str]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("checksum mismatch"));
    assert_eq!(fs::read(&installed_bin).unwrap(), v1_payload);

    let upgraded = run_installer(&["--variant", "slim", "--dir", dir_str]);
    assert!(
        upgraded.status.success(),
        "install.sh upgrade failed: {}",
        String::from_utf8_lossy(&upgraded.stderr)
    );
    assert_eq!(fs::read(&installed_bin).unwrap(), v2_payload);
    fixture.assert_user_state_preserved(&state_files);

    let traversal = run_installer(&["--variant", "slim", "--version", "../evil", "--dir", dir_str]);
    assert!(!traversal.status.success());
    assert!(
        String::from_utf8_lossy(&traversal.stderr).contains("invalid release tag"),
        "expected invalid release tag error, got: {}",
        String::from_utf8_lossy(&traversal.stderr)
    );

    let insecure_api = Command::new("sh")
        .arg(&install_script)
        .args(["--variant", "slim", "--dir", dir_str])
        .env_clear()
        .env("PATH", minimal_path)
        .env("HOME", &fixture.home)
        .env("LH_NON_INTERACTIVE", "1")
        .env("LH_RELEASE_API_URL", "http://example.com/api")
        .env("LH_RELEASE_DOWNLOAD_URL", &dl_url)
        .output()
        .unwrap();
    assert!(!insecure_api.status.success());
    assert!(
        String::from_utf8_lossy(&insecure_api.stderr).contains("HTTPS is required"),
        "expected HTTPS enforcement error, got: {}",
        String::from_utf8_lossy(&insecure_api.stderr)
    );

    let no_modify_home = fixture.base.join("home-no-modify");
    fs::create_dir_all(&no_modify_home).unwrap();
    let no_modify = Command::new("sh")
        .arg(&install_script)
        .args([
            "--variant",
            "slim",
            "--version",
            "0.0.1-rc1",
            "--dir",
            dir_str,
            "--no-modify-path",
        ])
        .env_clear()
        .env("PATH", minimal_path)
        .env("HOME", &no_modify_home)
        .env("SHELL", "/bin/sh")
        .env("LH_NON_INTERACTIVE", "1")
        .env("LH_RELEASE_API_URL", &api_url)
        .env("LH_RELEASE_DOWNLOAD_URL", &dl_url)
        .output()
        .unwrap();
    assert!(
        no_modify.status.success(),
        "install.sh --no-modify-path failed: {}",
        String::from_utf8_lossy(&no_modify.stderr)
    );
    assert!(!no_modify_home.join(".profile").exists());

    let quoted_home = fixture.base.join("home-quoted");
    let quoted_bin = fixture.base.join("bin'quoted");
    fs::create_dir_all(&quoted_home).unwrap();
    let quoted_bin_str = quoted_bin.to_str().unwrap();
    let modify = Command::new("sh")
        .arg(&install_script)
        .args([
            "--variant",
            "slim",
            "--version",
            "0.0.1-rc1",
            "--dir",
            quoted_bin_str,
            "--modify-path",
        ])
        .env_clear()
        .env("PATH", minimal_path)
        .env("HOME", &quoted_home)
        .env("SHELL", "/bin/sh")
        .env("LH_NON_INTERACTIVE", "1")
        .env("LH_RELEASE_API_URL", &api_url)
        .env("LH_RELEASE_DOWNLOAD_URL", &dl_url)
        .output()
        .unwrap();
    assert!(
        modify.status.success(),
        "install.sh --modify-path failed: {}",
        String::from_utf8_lossy(&modify.stderr)
    );
    let profile_path = quoted_home.join(".profile");
    let profile_text = fs::read_to_string(&profile_path).unwrap();
    assert!(profile_text.contains("# >>> lh path >>>"));
    assert!(profile_text.contains("bin'\\''quoted"));
    let sourced = Command::new("sh")
        .args(["-c", ". \"$HOME/.profile\" && command -v lh"])
        .env_clear()
        .env("PATH", minimal_path)
        .env("HOME", &quoted_home)
        .output()
        .unwrap();
    assert!(
        sourced.status.success(),
        "sourcing modified .profile failed: {}",
        String::from_utf8_lossy(&sourced.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&sourced.stdout).trim(),
        quoted_bin.join("lh").to_str().unwrap()
    );
}

fn seed_legacy_agy(ext_dir: &Path) {
    let agy_dir = ext_dir.join("agy");
    fs::create_dir_all(&agy_dir).unwrap();
    fs::write(
        agy_dir.join("extension.toml"),
        concat!(
            "name = \"agy\"\n",
            "version = \"0.1.0\"\n",
            "description = \"Antigravity CLI coding agent over ACP\"\n",
            "entry = \"main.lua\"\n",
            "primitives = []\n",
            "kinds = []\n",
            "\n",
            "[acp_agent]\n",
            "name = \"agy\"\n",
            "command = \"agy\"\n",
            "args = [\"acp\"]\n",
            "description = \"Antigravity CLI coding agent over ACP\"\n",
            "install_hint = \"Install agy CLI so `agy acp` is on PATH\"\n",
            "default_enabled = false\n",
        ),
    )
    .unwrap();
    fs::write(agy_dir.join("main.lua"), "return {}\n").unwrap();
}

#[test]
fn update_refreshes_official_extensions_and_respects_removals_and_edits() {
    let fixture_a = UpdateFixture::new("official-current");
    let data_dir_a = lh_core::user_data_directory(&fixture_a.home);
    let ext_dir_a = data_dir_a.join("extensions");
    fs::create_dir_all(&ext_dir_a).unwrap();
    let sentinel_a = data_dir_a.join(".official-extensions-seeded");
    fs::write(&sentinel_a, "1\nclaude\nagy\n").unwrap();
    seed_legacy_agy(&ext_dir_a);
    let openai_dir = ext_dir_a.join("openai");
    fs::create_dir_all(&openai_dir).unwrap();
    let edited_openai = concat!(
        "name = \"openai\"\n",
        "version = \"0.1.0\"\n",
        "description = \"Custom local OpenAI description\"\n",
        "primitives = []\n",
        "kinds = []\n",
    );
    fs::write(openai_dir.join("extension.toml"), edited_openai).unwrap();

    let current_ver = env!("CARGO_PKG_VERSION");
    let mut routes_a = HashMap::new();
    routes_a.insert(
        "/api".to_owned(),
        (
            200,
            format!(
                r#"[{{"tag_name":"{current_ver}","draft":false,"published_at":"2026-11-29T01:00:00Z"}}]"#
            )
            .into_bytes(),
        ),
    );
    let server_a = StubReleaseServer::start(routes_a);
    let api_url_a = format!("{}/api", server_a.base_url);
    let dl_url_a = format!("{}/dl", server_a.base_url);
    let target_bin_a = fixture_a.bin_dir.join(target_binary_name());
    fs::write(&target_bin_a, b"current-lh-binary").unwrap();

    let check = Command::new(env!("CARGO_BIN_EXE_lh"))
        .args(["update", "--check"])
        .env("HOME", &fixture_a.home)
        .env("LH_RELEASE_API_URL", &api_url_a)
        .env("LH_RELEASE_DOWNLOAD_URL", &dl_url_a)
        .env("LH_UPDATE_TARGET_BIN", &target_bin_a)
        .output()
        .unwrap();
    assert!(
        check.status.success(),
        "update --check failed: {}",
        String::from_utf8_lossy(&check.stderr)
    );
    assert!(ext_dir_a.join("agy").join("main.lua").is_file());
    assert!(!ext_dir_a.join("codex").exists());
    assert_eq!(fs::read_to_string(&sentinel_a).unwrap(), "1\nclaude\nagy\n");

    let current_update = Command::new(env!("CARGO_BIN_EXE_lh"))
        .args(["update"])
        .env("HOME", &fixture_a.home)
        .env("LH_RELEASE_API_URL", &api_url_a)
        .env("LH_RELEASE_DOWNLOAD_URL", &dl_url_a)
        .env("LH_UPDATE_TARGET_BIN", &target_bin_a)
        .output()
        .unwrap();
    assert!(
        current_update.status.success(),
        "up-to-date update failed: {}",
        String::from_utf8_lossy(&current_update.stderr)
    );
    let current_out = String::from_utf8_lossy(&current_update.stdout);
    let agy_manifest_a = fs::read_to_string(ext_dir_a.join("agy").join("extension.toml")).unwrap();
    assert!(!agy_manifest_a.contains("entry = \"main.lua\""));
    assert!(!ext_dir_a.join("agy").join("main.lua").exists());
    assert!(ext_dir_a.join("codex").join("extension.toml").is_file());
    assert!(!ext_dir_a.join("codex").join("main.lua").exists());
    assert!(!ext_dir_a.join("web_search").exists());
    assert_eq!(
        fs::read_to_string(openai_dir.join("extension.toml")).unwrap(),
        edited_openai
    );
    assert!(
        current_out.contains("openai"),
        "expected skipped openai notice in:\n{current_out}"
    );
    assert!(
        fs::read_to_string(&sentinel_a)
            .unwrap()
            .trim_start()
            .starts_with('{')
    );

    let fixture_b = UpdateFixture::new("official-upgrade");
    let data_dir_b = lh_core::user_data_directory(&fixture_b.home);
    let ext_dir_b = data_dir_b.join("extensions");
    fs::create_dir_all(&ext_dir_b).unwrap();
    fs::write(data_dir_b.join(".official-extensions-seeded"), "agy\n").unwrap();
    seed_legacy_agy(&ext_dir_b);

    let target_bin_b = fixture_b.bin_dir.join(target_binary_name());
    fs::write(&target_bin_b, b"original-lh-binary").unwrap();
    let real_bin_bytes = fs::read(env!("CARGO_BIN_EXE_lh")).unwrap();
    let asset = current_asset_name();
    let archive = build_archive(&real_bin_bytes, &fixture_b.base);
    let sha = sha256_hex(&archive);

    let mut routes_b = HashMap::new();
    routes_b.insert(
        "/api".to_owned(),
        (
            200,
            br#"[{"tag_name":"9.9.9","draft":false,"published_at":"2026-11-29T01:00:00Z"}]"#
                .to_vec(),
        ),
    );
    routes_b.insert(
        "/dl/9.9.9/SHA256SUMS.txt".to_owned(),
        (200, format!("{sha}  {asset}\n").into_bytes()),
    );
    routes_b.insert(format!("/dl/9.9.9/{asset}"), (200, archive));
    let server_b = StubReleaseServer::start(routes_b);
    let api_url_b = format!("{}/api", server_b.base_url);
    let dl_url_b = format!("{}/dl", server_b.base_url);

    let upgrade = Command::new(env!("CARGO_BIN_EXE_lh"))
        .args(["update"])
        .env("HOME", &fixture_b.home)
        .env("LH_RELEASE_API_URL", &api_url_b)
        .env("LH_RELEASE_DOWNLOAD_URL", &dl_url_b)
        .env("LH_UPDATE_TARGET_BIN", &target_bin_b)
        .output()
        .unwrap();
    assert!(
        upgrade.status.success(),
        "upgrade failed: {}",
        String::from_utf8_lossy(&upgrade.stderr)
    );
    let upgrade_err = String::from_utf8_lossy(&upgrade.stderr);
    assert!(
        upgrade_err.contains("[5/5]"),
        "expected [5/5] stage on stderr:\n{upgrade_err}"
    );
    let agy_manifest_b = fs::read_to_string(ext_dir_b.join("agy").join("extension.toml")).unwrap();
    assert!(!agy_manifest_b.contains("entry = \"main.lua\""));
    assert!(!ext_dir_b.join("agy").join("main.lua").exists());
}
