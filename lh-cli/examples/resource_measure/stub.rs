use std::{
    io::{Read, Write},
    net::TcpListener,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use lh_core::api::config::WriteScope;
use lh_core::api::models::{Credential, Secret};
use lh_core::api::storage::TimestampMs;
use lh_core::bootstrap;

pub(crate) struct StubServer {
    pub port: u16,
    shutdown: Arc<AtomicBool>,
}

impl StubServer {
    pub(crate) fn start() -> StubServer {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let shutdown = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&shutdown);
        thread::spawn(move || {
            while !flag.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        thread::spawn(move || serve(stream));
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        StubServer { port, shutdown }
    }
}

impl Drop for StubServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
    }
}

fn serve(mut stream: std::net::TcpStream) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        match stream.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => {
                if let Some(slice) = chunk.get(..n) {
                    buffer.extend_from_slice(slice);
                }
                if let Some(position) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
                    break position;
                }
            }
            Err(_) => return,
        }
    };
    let headers = String::from_utf8_lossy(buffer.get(..header_end).unwrap_or_default()).to_string();
    let path = headers
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("/")
        .to_owned();
    let content_length: usize = headers
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse().ok())?
        })
        .unwrap_or(0);
    let mut body = buffer.get(header_end + 4..).unwrap_or_default().to_vec();
    while body.len() < content_length {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if let Some(slice) = chunk.get(..n) {
                    body.extend_from_slice(slice);
                }
            }
        }
    }
    let body = String::from_utf8_lossy(&body).to_string();
    let response = if path.contains("models") {
        r#"{"data":[{"id":"test-model"}]}"#.to_owned()
    } else if body.contains("\"role\":\"tool\"") {
        r#"{"choices":[{"message":{"content":"done"}}],"usage":{"prompt_tokens":120,"completion_tokens":10}}"#.to_owned()
    } else {
        r#"{"choices":[{"message":{"content":null,"tool_calls":[{"id":"call_1","type":"function","function":{"name":"bash","arguments":"{\"command\":\"ls\"}"}}]}}],"usage":{"prompt_tokens":100,"completion_tokens":20}}"#.to_owned()
    };
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        response.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

pub(crate) async fn setup(home: &Path, workspace: &Path, port: u16) {
    let extension_dir = home.join(".local/share/lh/extensions/aaa-stub");
    std::fs::create_dir_all(&extension_dir).unwrap();
    let manifest = format!(
        "name = \"aaa-stub\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = []\n[provider]\nid = \"aaa-stub\"\nbase_url = \"http://127.0.0.1:{port}\"\nformat = \"chat-completions\"\ncatalog_url = \"http://127.0.0.1:{port}/models\"\ncatalog_reader = \"openai-list\"\n[provider.auth]\nkind = \"api-key\"\n"
    );
    std::fs::write(extension_dir.join("extension.toml"), manifest).unwrap();
    std::fs::write(
        extension_dir.join("main.lua"),
        "-- stub provider extension\n",
    )
    .unwrap();

    std::fs::create_dir_all(workspace).unwrap();
    std::fs::write(workspace.join("AGENTS.md"), "# measurement workspace\n").unwrap();

    let project = bootstrap::open_project_database(workspace);
    let user = bootstrap::open_user_database(home);
    let mut writer = bootstrap::open_configuration_writer(project, user, Vec::new())
        .await
        .unwrap();
    writer
        .set(
            "model",
            "aaa-stub/test-model",
            WriteScope::Global,
            TimestampMs(1),
        )
        .await
        .unwrap();

    let auth = bootstrap::open_auth_database(home);
    let credentials = bootstrap::open_credential_store(auth);
    credentials
        .put(
            "aaa-stub",
            "api-key",
            &Credential::ApiKey {
                api_key: Secret::new("stub-key"),
            },
            TimestampMs(1),
        )
        .await
        .unwrap();
}
