use std::{
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    thread,
    time::Duration,
};

use lh_e2e::pty::Pty;

use super::UpdateFixture;

const CTRL_C: &str = "\x03";
const SHELL_SETTLE_TIME: Duration = Duration::from_millis(200);
const STALLED_ARCHIVE_BYTES: usize = 1_000_000;
const SENT_ARCHIVE_BYTES: usize = 400_000;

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
            let _ = stream.write_all(&vec![0u8; SENT_ARCHIVE_BYTES]);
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
