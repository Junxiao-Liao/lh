#[cfg(unix)]
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

#[cfg(unix)]
use lh_e2e::failure_details::ShownCommand;

#[cfg(unix)]
use super::{UpdateFixture, build_archive, sha256_hex};

#[cfg(unix)]
const MINIMAL_PATH: &str = "/usr/bin:/bin";

#[cfg(unix)]
struct InstallerRunner {
    script: PathBuf,
    search_path: String,
    api_url: String,
    dl_url: String,
}

#[cfg(unix)]
impl InstallerRunner {
    fn new(server: &lh_e2e::mock_llm::StaticReleaseServer) -> Self {
        let script = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("scripts/install/install.sh");
        assert!(script.is_file());
        Self {
            script,
            search_path: MINIMAL_PATH.to_owned(),
            api_url: format!("{}/api", server.base_url()),
            dl_url: format!("{}/dl", server.base_url()),
        }
    }

    fn run(&self, home: &Path, args: &[&str], api_override: Option<&str>) -> Output {
        Command::new("sh")
            .arg(&self.script)
            .args(args)
            .env_clear()
            .env("PATH", &self.search_path)
            .env("HOME", home)
            .env("SHELL", "/bin/sh")
            .env("LH_NON_INTERACTIVE", "1")
            .env("LH_RELEASE_API_URL", api_override.unwrap_or(&self.api_url))
            .env("LH_RELEASE_DOWNLOAD_URL", &self.dl_url)
            .shown_output()
            .unwrap()
    }
}

#[cfg(unix)]
fn build_installer_routes(
    base: &Path,
    asset: &str,
    v1_payload: &[u8],
    v2_payload: &[u8],
) -> HashMap<String, (u16, Vec<u8>)> {
    let v1_archive = build_archive(v1_payload, base);
    let v2_archive = build_archive(v2_payload, base);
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
    routes
}

#[cfg(unix)]
fn verify_installer_rejections(runner: &InstallerRunner, fixture: &UpdateFixture, dir_str: &str) {
    let traversal = runner.run(
        &fixture.home,
        &[
            "--variant",
            "slim",
            "--version",
            "../evil",
            "--dir",
            dir_str,
        ],
        None,
    );
    assert!(!traversal.status.success());
    assert!(String::from_utf8_lossy(&traversal.stderr).contains("invalid release tag"));

    let insecure = runner.run(
        &fixture.home,
        &["--variant", "slim", "--dir", dir_str],
        Some("http://example.com/api"),
    );
    assert!(!insecure.status.success());
    assert!(String::from_utf8_lossy(&insecure.stderr).contains("HTTPS is required"));
}

#[cfg(unix)]
fn verify_installer_path_modifications(
    runner: &InstallerRunner,
    fixture: &UpdateFixture,
    dir_str: &str,
) {
    let no_modify_home = fixture.base.join("home-no-modify");
    fs::create_dir_all(&no_modify_home).unwrap();
    let no_modify = runner.run(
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
        None,
    );
    assert!(no_modify.status.success());
    assert!(!no_modify_home.join(".profile").exists());

    let quoted_home = fixture.base.join("home-quoted");
    let quoted_bin = fixture.base.join("bin'quoted");
    fs::create_dir_all(&quoted_home).unwrap();
    let modify = runner.run(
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
        None,
    );
    assert!(modify.status.success());
    let profile_text = fs::read_to_string(quoted_home.join(".profile")).unwrap();
    assert!(profile_text.contains("# >>> lh path >>>"));
    assert!(profile_text.contains("bin'\\''quoted"));
    let sourced = Command::new("sh")
        .args(["-c", ". \"$HOME/.profile\" && command -v lh"])
        .env_clear()
        .env("PATH", MINIMAL_PATH)
        .env("HOME", &quoted_home)
        .shown_output()
        .unwrap();
    assert!(sourced.status.success());
    assert_eq!(
        String::from_utf8_lossy(&sourced.stdout).trim(),
        quoted_bin.join("lh").to_str().unwrap()
    );
}

#[cfg(unix)]
#[test]
fn shell_installer_verifies_checksums_and_preserves_state_without_toolchain() {
    let fixture = UpdateFixture::new("install-sh");
    let state_files = fixture.seed_user_state();
    let system = if cfg!(target_os = "linux") {
        "unknown-linux-gnu"
    } else {
        "apple-darwin"
    };
    let asset = &format!("lh-slim-{}-{system}.tar.gz", std::env::consts::ARCH);
    let v1_payload = b"#!/bin/sh\necho lh-v1\n";
    let v2_payload = b"#!/bin/sh\necho lh-v2\n";
    let routes = build_installer_routes(&fixture.base, asset, v1_payload, v2_payload);
    let server = lh_e2e::mock_llm::StaticReleaseServer::start(routes);
    let runner = InstallerRunner::new(&server);
    let dir_str = fixture.bin_dir.to_str().unwrap();

    let first = runner.run(
        &fixture.home,
        &[
            "--variant",
            "slim",
            "--version",
            "0.0.1-rc1",
            "--dir",
            dir_str,
        ],
        None,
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

    let bad = runner.run(
        &fixture.home,
        &[
            "--variant",
            "slim",
            "--version",
            "0.0.1-bad",
            "--dir",
            dir_str,
        ],
        None,
    );
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("checksum mismatch"));
    assert_eq!(fs::read(&installed_bin).unwrap(), v1_payload);

    let upgraded = runner.run(
        &fixture.home,
        &["--variant", "slim", "--dir", dir_str],
        None,
    );
    assert!(
        upgraded.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&upgraded.stderr)
    );
    assert_eq!(fs::read(&installed_bin).unwrap(), v2_payload);
    fixture.assert_user_state_preserved(&state_files);

    verify_installer_rejections(&runner, &fixture, dir_str);
    verify_installer_path_modifications(&runner, &fixture, dir_str);
}

#[cfg(unix)]
fn pretend_platform(directory: &Path, system: &str, machine: &str) -> String {
    use std::os::unix::fs::PermissionsExt as _;

    fs::create_dir_all(directory).unwrap();
    let uname = directory.join("uname");
    fs::write(
        &uname,
        format!("#!/bin/sh\ncase \"$1\" in -m) echo {machine} ;; *) echo {system} ;; esac\n"),
    )
    .unwrap();
    fs::set_permissions(&uname, fs::Permissions::from_mode(0o755)).unwrap();
    format!("{}:{MINIMAL_PATH}", directory.display())
}

#[cfg(unix)]
#[test]
fn shell_installer_names_the_state_directory_of_the_platform_it_runs_on() {
    for (system, machine, asset, state_directory) in [
        (
            "Linux",
            "x86_64",
            "lh-slim-x86_64-unknown-linux-gnu.tar.gz",
            ".local/share/lh",
        ),
        (
            "Linux",
            "aarch64",
            "lh-slim-aarch64-unknown-linux-gnu.tar.gz",
            ".local/share/lh",
        ),
        (
            "Darwin",
            "arm64",
            "lh-slim-aarch64-apple-darwin.tar.gz",
            "Library/Application Support/lh",
        ),
    ] {
        let fixture = UpdateFixture::new("install-state-path");
        let payload = b"#!/bin/sh\necho lh\n";
        let server = lh_e2e::mock_llm::StaticReleaseServer::start(build_installer_routes(
            &fixture.base,
            asset,
            payload,
            payload,
        ));
        let mut runner = InstallerRunner::new(&server);
        runner.search_path = pretend_platform(&fixture.base.join("platform"), system, machine);
        let output = runner.run(
            &fixture.home,
            &[
                "--variant",
                "slim",
                "--version",
                "0.0.1-rc1",
                "--dir",
                fixture.bin_dir.to_str().unwrap(),
                "--no-modify-path",
            ],
            None,
        );
        assert!(
            output.status.success(),
            "stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let expected = format!(
            "Data directory: {}\n",
            fixture.home.join(state_directory).display()
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains(&expected),
            "expected {expected:?} on {system}: {stdout}"
        );
    }
}

#[cfg(unix)]
#[test]
fn shell_installer_takes_slim_by_itself_and_refuses_bundled_on_arm() {
    let fixture = UpdateFixture::new("install-arm");
    let payload = b"#!/bin/sh\necho lh\n";
    let server = lh_e2e::mock_llm::StaticReleaseServer::start(build_installer_routes(
        &fixture.base,
        "lh-slim-aarch64-unknown-linux-gnu.tar.gz",
        payload,
        payload,
    ));
    let mut runner = InstallerRunner::new(&server);
    runner.search_path = pretend_platform(&fixture.base.join("platform"), "Linux", "aarch64");
    let directory = fixture.bin_dir.to_str().unwrap();
    let choices = ["--version", "0.0.1-rc1", "--dir", directory, "--yes"];

    let refused = runner.run(
        &fixture.home,
        &[&choices[..], &["--variant", "bundled"]].concat(),
        None,
    );
    let reason = String::from_utf8_lossy(&refused.stderr);
    assert!(!refused.status.success(), "{refused:?}");
    assert!(
        reason.contains("supports only the slim variant"),
        "{reason}"
    );

    let installed = runner.run(&fixture.home, &choices, None);
    assert!(installed.status.success(), "{installed:?}");
    assert_eq!(fs::read(fixture.bin_dir.join("lh")).unwrap(), payload);
}
