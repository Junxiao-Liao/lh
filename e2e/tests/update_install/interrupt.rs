use std::{
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    thread,
    time::Duration,
};

use lh_e2e::fixtures::{isolated_env_pairs, isolated_env_removals};
use lh_e2e::pty::{Pty, SpawnOptions};

use super::{UpdateFixture, target_binary_name};

const CTRL_C: &str = "\x03";
#[cfg(target_os = "linux")]
const SHELL_SETTLE_TIME: Duration = Duration::from_millis(200);
const UNINSTALL_FILE_COUNT: usize = 40_000;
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
    for shell in ["sh", "bash"] {
        for (args, reached) in [
            (vec![], "Choose [1/2]"),
            (vec!["--variant", "slim"], "Downloading lh 9.9.9"),
        ] {
            let fixture = UpdateFixture::new("install-sh-interrupt");
            let mut pty = spawn_installer(&fixture, shell, &server, &args);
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

fn spawn_lh(
    fixture: &UpdateFixture,
    cols: u16,
    args: &[&str],
    environment: &[(&str, &str)],
) -> Pty {
    let isolated = isolated_env_pairs(&fixture.home);
    let mut variables: Vec<(&str, &str)> = isolated
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    variables.push(("TERM", "xterm-256color"));
    variables.extend(environment);
    Pty::spawn_with_options(
        lh_e2e::lh_bin(),
        args,
        &variables,
        &fixture.base,
        SpawnOptions {
            cols,
            rows: 24,
            remove_envs: isolated_env_removals(),
            crash_log_path: Some(fixture.roots().crash_log()),
        },
    )
    .unwrap()
}

fn press_ctrl_c_and_expect_a_clean_exit(pty: &mut Pty, message: &str) -> String {
    pty.write(CTRL_C).unwrap();
    let status = pty.wait_for_exit(Duration::from_secs(10)).unwrap();
    let screen = pty.screen_text();
    assert_eq!(status.exit_code(), 130, "{screen}");
    assert!(screen.contains(message), "{screen}");
    let is_live_line = |line: &str| {
        line.contains('%') || line.contains(|glyph| ('\u{2800}'..='\u{28ff}').contains(&glyph))
    };
    assert!(!screen.lines().any(is_live_line), "{screen}");
    screen
}

#[test]
fn ctrl_c_during_the_update_download_removes_the_live_line_and_the_staging_files() {
    let server = start_release_server_with_stalling_download();
    for cols in [120, 60] {
        let fixture = UpdateFixture::new("update-interrupt");
        let target = fixture.bin_dir.join(target_binary_name());
        fs::write(&target, b"original-lh-binary").unwrap();
        let mut pty = spawn_lh(
            &fixture,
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
    let mut pty = spawn_lh(&fixture, 60, &["install", &source], &[]);
    let (_connection, _) = listener.accept().unwrap();
    pty.read_until("Installing", Duration::from_secs(10))
        .unwrap();
    let staging = fixture.roots().staging_dir();
    assert_eq!(directory_entries(&staging).len(), 1);

    let screen = press_ctrl_c_and_expect_a_clean_exit(&mut pty, "lh: cancelled");
    assert!(!screen.contains("git clone"), "{screen}");
    assert!(directory_entries(&staging).is_empty(), "{screen}");
}

#[test]
fn ctrl_c_stops_an_official_sync_that_waits_for_another_lh() {
    let fixture = UpdateFixture::new("sync-interrupt");
    let lock_path = fixture.roots().official_extensions_lock_file();
    fs::create_dir_all(lock_path.parent().unwrap()).unwrap();
    let lock = fs::File::create(&lock_path).unwrap();
    lock.lock().unwrap();
    let mut pty = spawn_lh(&fixture, 60, &["ext", "sync", "--official"], &[]);
    pty.read_until("0%", Duration::from_secs(10)).unwrap();

    press_ctrl_c_and_expect_a_clean_exit(&mut pty, "lh: cancelled");
}

#[test]
fn ctrl_c_during_uninstall_stops_deleting_and_names_what_is_left() {
    let fixture = UpdateFixture::new("uninstall-interrupt");
    let target = fixture.bin_dir.join(target_binary_name());
    fs::write(&target, b"original-lh-binary").unwrap();
    let data_directory = fixture.roots().data_dir().to_path_buf();
    let crowded = data_directory.join("crowded");
    fs::create_dir_all(&crowded).unwrap();
    for index in 0..UNINSTALL_FILE_COUNT {
        fs::File::create(crowded.join(index.to_string())).unwrap();
    }
    let mut pty = spawn_lh(
        &fixture,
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
