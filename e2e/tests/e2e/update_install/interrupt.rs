use std::{
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    thread,
    time::{Duration, Instant},
};

use lh_e2e::pty::Pty;
use serde_json::json;

use super::{UpdateFixture, assert_no_live_line, sha256_hex, target_binary_name};

const CTRL_C: &str = "\x03";
#[cfg(target_os = "linux")]
const SHELL_SETTLE_TIME: Duration = Duration::from_millis(200);
const CROWDED_FILE_COUNT: usize = 40_000;
const STALLED_ARCHIVE_BYTES: usize = 1_000_000;
const CHUNK_BYTES: usize = 100_000;
const SENT_CHUNKS: usize = 4;

fn answer_release_request(mut stream: TcpStream) {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        match stream.read(&mut byte) {
            Ok(1) => head.push(byte[0]),
            _ => return,
        }
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    let path = head.split_whitespace().nth(1).unwrap_or_default();
    if path.ends_with(".tar.gz") || path.ends_with(".zip") {
        let _ = stream.write_all(
            format!("HTTP/1.1 200 OK\r\nContent-Length: {STALLED_ARCHIVE_BYTES}\r\n\r\n")
                .as_bytes(),
        );
        if head.starts_with("GET ") {
            for _ in 0..SENT_CHUNKS {
                let _ = stream.write_all(&[0u8; CHUNK_BYTES]);
                thread::sleep(Duration::from_millis(100));
            }
        }
        let _ = stream.read(&mut byte);
        return;
    }
    let body = if path.ends_with("SHA256SUMS.txt") {
        ["lh-slim", "lh-bundled"]
            .iter()
            .flat_map(|name| {
                [
                    "x86_64-unknown-linux-gnu.tar.gz",
                    "aarch64-unknown-linux-gnu.tar.gz",
                    "aarch64-apple-darwin.tar.gz",
                    "x86_64-pc-windows-msvc.zip",
                ]
                .map(|target| format!("{}  {name}-{target}\n", "0".repeat(64)))
            })
            .collect()
    } else if path.ends_with("/latest") {
        r#"{"tag_name":"9.9.9"}"#.to_owned()
    } else {
        r#"[{"tag_name":"9.9.9","published_at":"2026-11-29T01:00:00Z"}]"#.to_owned()
    };
    let _ = stream.write_all(
        format!(
            "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .as_bytes(),
    );
}

fn start_release_server_with_stalling_download() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            thread::spawn(move || answer_release_request(stream));
        }
    });
    format!("http://{address}")
}

fn directory_entries(directory: &Path) -> Vec<String> {
    fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

#[cfg(target_os = "linux")]
fn spawn_installer(fixture: &UpdateFixture, shell: &str, server: &str, args: &[&str]) -> Pty {
    let script = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("scripts/install/install.sh");
    let temporary = fixture.base.join("tmp");
    fs::create_dir_all(&temporary).unwrap();
    let environment = [
        "PATH=/usr/bin:/bin".to_owned(),
        "TERM=xterm-256color".to_owned(),
        format!("HOME={}", fixture.home.display()),
        format!("TMPDIR={}", temporary.display()),
        format!("LH_RELEASE_API_URL={server}/api"),
        format!("LH_RELEASE_DOWNLOAD_URL={server}/dl"),
    ];
    let mut arguments = vec!["-i"];
    arguments.extend(environment.iter().map(String::as_str));
    arguments.extend([
        shell,
        script.to_str().unwrap(),
        "--dir",
        fixture.bin_dir.to_str().unwrap(),
    ]);
    arguments.extend(args);
    Pty::spawn_sized("/usr/bin/env", &arguments, &[], &fixture.base, 120, 24).unwrap()
}

#[cfg(target_os = "linux")]
#[test]
fn ctrl_c_stops_the_shell_installer_at_its_prompt_and_during_the_download() {
    let server = start_release_server_with_stalling_download();
    let has_two_variants = cfg!(target_arch = "x86_64");
    let prompt = has_two_variants.then_some((vec![], "Choose [1/2]"));
    let download = (vec!["--variant", "slim"], "Downloading lh 9.9.9");
    for shell in ["sh", "bash"] {
        for (args, reached) in prompt.iter().chain([&download]) {
            let fixture = UpdateFixture::new("install-sh-interrupt");
            let mut pty = spawn_installer(&fixture, shell, &server, args);
            pty.read_until(reached, Duration::from_secs(10)).unwrap();
            pty.read_for(SHELL_SETTLE_TIME);
            pty.write(CTRL_C).unwrap();
            let status = pty.wait_for_exit(Duration::from_secs(10)).unwrap();
            let screen = pty.screen_text();
            assert_eq!(status.exit_code(), 130, "{shell} {args:?}: {screen}");
            assert!(!screen.contains("failed"), "{shell} {args:?}: {screen}");
            assert!(directory_entries(&fixture.bin_dir).is_empty(), "{screen}");
            assert!(
                directory_entries(&fixture.base.join("tmp")).is_empty(),
                "{screen}"
            );
        }
    }
}

fn press_ctrl_c_and_expect_a_clean_exit(pty: &mut Pty, message: &str) -> String {
    pty.write(CTRL_C).unwrap();
    let status = pty.wait_for_exit(Duration::from_secs(10)).unwrap();
    let screen = pty.screen_text();
    assert_eq!(status.exit_code(), 130, "{screen}");
    assert!(screen.contains(message), "{screen}");
    assert_no_live_line(&screen);
    screen
}

#[test]
fn ctrl_c_during_the_update_download_removes_the_live_line_and_the_staging_files() {
    let server = start_release_server_with_stalling_download();
    for cols in [120, 60] {
        let fixture = UpdateFixture::new("update-interrupt");
        let target = fixture.bin_dir.join(target_binary_name());
        fs::write(&target, b"original-lh-binary").unwrap();
        let mut pty = fixture.spawn_in_terminal(
            cols,
            &["update"],
            &[
                ("LH_RELEASE_API_URL", &format!("{server}/api")),
                ("LH_RELEASE_DOWNLOAD_URL", &format!("{server}/dl")),
                ("LH_UPDATE_TARGET_BIN", target.to_str().unwrap()),
            ],
        );
        pty.read_until("%", Duration::from_secs(10)).unwrap();
        let staging = fixture.roots().staging_dir();
        assert_eq!(directory_entries(&staging).len(), 1);

        let screen = press_ctrl_c_and_expect_a_clean_exit(&mut pty, "lh: update cancelled");
        assert!(directory_entries(&staging).is_empty(), "{screen}");
        assert_eq!(fs::read(&target).unwrap(), b"original-lh-binary");
    }
}

#[test]
fn ctrl_c_stops_an_extension_install_that_waits_for_its_git_server() {
    let fixture = UpdateFixture::new("install-interrupt");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let source = format!(
        "http://127.0.0.1:{}/user/extension",
        listener.local_addr().unwrap().port()
    );
    let mut pty = fixture.spawn_in_terminal(60, &["install", &source], &[]);
    let (_connection, _) = listener.accept().unwrap();
    pty.read_until("Installing", Duration::from_secs(10))
        .unwrap();
    let staging = fixture.roots().staging_dir();
    assert_eq!(directory_entries(&staging).len(), 1);

    let screen = press_ctrl_c_and_expect_a_clean_exit(&mut pty, "lh: cancelled");
    assert!(!screen.contains("git clone"), "{screen}");
    assert!(directory_entries(&staging).is_empty(), "{screen}");
}

#[cfg(all(feature = "bundled", target_os = "linux"))]
#[test]
fn ctrl_c_during_the_sandbox_setup_says_that_it_was_cancelled() {
    let fixture = UpdateFixture::new("sandbox-interrupt");
    let silent_proxy = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", silent_proxy.local_addr().unwrap());
    let mut pty = fixture.spawn_in_terminal(
        80,
        &["sandbox", "setup"],
        &[
            ("HTTPS_PROXY", &address),
            ("https_proxy", &address),
            ("NO_PROXY", ""),
            ("no_proxy", ""),
        ],
    );
    let (_connection, _) = silent_proxy.accept().unwrap();

    let screen = press_ctrl_c_and_expect_a_clean_exit(&mut pty, "lh: cancelled");
    assert!(!screen.contains("failed"), "{screen}");
}

#[test]
fn ctrl_c_stops_an_official_sync_that_waits_for_another_lh() {
    let fixture = UpdateFixture::new("sync-interrupt");
    let lock_path = fixture.roots().official_extensions_lock_file();
    fs::create_dir_all(lock_path.parent().unwrap()).unwrap();
    let lock = fs::File::create(&lock_path).unwrap();
    lock.lock().unwrap();
    let mut pty = fixture.spawn_in_terminal(60, &["ext", "sync", "--official"], &[]);
    pty.read_until("0%", Duration::from_secs(10)).unwrap();

    press_ctrl_c_and_expect_a_clean_exit(&mut pty, "lh: cancelled");
}

fn create_crowded_directory(directory: &Path) {
    fs::create_dir_all(directory).unwrap();
    for index in 0..CROWDED_FILE_COUNT {
        fs::File::create(directory.join(index.to_string())).unwrap();
    }
}

fn install_crowded_older_openai(fixture: &UpdateFixture) {
    const OLDER_MANIFEST: &str = "name = \"openai\"\nversion = \"0.0.1\"\n";
    let directory = fixture.roots().global_extensions_dir().join("openai");
    create_crowded_directory(&directory);
    fs::write(directory.join("extension.toml"), OLDER_MANIFEST).unwrap();
    let content = [
        b"extension.toml\0",
        (OLDER_MANIFEST.len() as u64).to_le_bytes().as_slice(),
        OLDER_MANIFEST.as_bytes(),
    ]
    .concat();
    let state = json!({
        "synced_version": "0.0.1",
        "extensions": {
            "openai": { "version": "0.0.1", "content_hash": sha256_hex(&content) },
        },
    });
    let state_file = fixture.roots().official_extensions_state_file();
    fs::create_dir_all(state_file.parent().unwrap()).unwrap();
    fs::write(state_file, state.to_string()).unwrap();
}

fn wait_until_exists(path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !path.exists() {
        assert!(Instant::now() < deadline, "{} is missing", path.display());
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn ctrl_c_between_two_official_extensions_records_the_finished_ones() {
    for (args, message) in [
        (&["install", "official"][..], "run the command again"),
        (&["ext", "sync", "--official"], "set up on the next start"),
    ] {
        let fixture = UpdateFixture::new("official-interrupt");
        let extensions = fixture.roots().global_extensions_dir();
        install_crowded_older_openai(&fixture);
        let mut pty = fixture.spawn_in_terminal(120, args, &[]);
        wait_until_exists(&extensions.join("openrouter/extension.toml"));

        let screen = press_ctrl_c_and_expect_a_clean_exit(&mut pty, message);
        assert!(!extensions.join("web_searcharvester").exists(), "{screen}");
        let state = fs::read_to_string(fixture.roots().official_extensions_state_file()).unwrap();
        assert!(state.contains("openrouter"), "{state}");
        assert!(!state.contains("web_searcharvester"), "{state}");
    }
}

#[test]
fn ctrl_c_during_uninstall_stops_deleting_and_names_what_is_left() {
    let fixture = UpdateFixture::new("uninstall-interrupt");
    let target = fixture.bin_dir.join(target_binary_name());
    fs::write(&target, b"original-lh-binary").unwrap();
    let data_directory = fixture.roots().data_dir().to_path_buf();
    create_crowded_directory(&data_directory.join("crowded"));
    let mut pty = fixture.spawn_in_terminal(
        60,
        &["uninstall", "--yes", "--remove-data"],
        &[("LH_UPDATE_TARGET_BIN", target.to_str().unwrap())],
    );
    pty.read_until("Removing data", Duration::from_secs(30))
        .unwrap();

    let screen = press_ctrl_c_and_expect_a_clean_exit(&mut pty, "lh: uninstall cancelled");
    assert!(!screen.contains("Uninstall complete"), "{screen}");
    assert!(
        screen
            .replace('\n', "")
            .contains(data_directory.to_str().unwrap()),
        "{screen}"
    );
    assert!(!target.exists());
    assert!(data_directory.exists());
}
