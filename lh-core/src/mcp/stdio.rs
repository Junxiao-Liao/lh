use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

use process_wrap::std::ChildWrapper;
use serde_json::{Value as Json, json};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::tools::bash::spawn_in_process_tree;

use super::{
    error::McpError,
    protocol::{MAX_MESSAGE_BYTES, McpTransport, extract_jsonrpc_result},
    types::McpServerConfig,
};

type PendingMap = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Json, McpError>>>>>;

pub(super) struct StdioMcpTransport {
    server_name: String,
    next_id: AtomicU64,
    writer: Mutex<Option<mpsc::UnboundedSender<String>>>,
    pending: PendingMap,
    alive: Arc<AtomicBool>,
    child: Mutex<Option<Box<dyn ChildWrapper>>>,
}

impl StdioMcpTransport {
    pub(super) fn connect(
        config: &McpServerConfig,
        workspace_root: &Path,
    ) -> Result<Self, McpError> {
        let command = config
            .command
            .as_deref()
            .filter(|cmd| !cmd.trim().is_empty())
            .ok_or_else(|| McpError::MissingCommand {
                name: config.name.clone(),
            })?;
        let mut builder = Command::new(command);
        builder
            .args(&config.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let working_dir = config
            .cwd
            .as_deref()
            .map(Path::new)
            .filter(|path| !path.as_os_str().is_empty())
            .map_or_else(
                || workspace_root.to_path_buf(),
                |path| {
                    if path.is_absolute() {
                        path.to_path_buf()
                    } else {
                        workspace_root.join(path)
                    }
                },
            );
        builder.current_dir(working_dir);
        for (key, value) in &config.env {
            builder.env(key, value);
        }
        let mut child =
            spawn_in_process_tree(builder).map_err(|error| McpError::ConnectFailed {
                name: config.name.clone(),
                detail: error.to_string(),
            })?;
        let stdin = child
            .stdin()
            .take()
            .ok_or_else(|| McpError::ConnectFailed {
                name: config.name.clone(),
                detail: "stdin pipe unavailable".to_owned(),
            })?;
        let stdout = child
            .stdout()
            .take()
            .ok_or_else(|| McpError::ConnectFailed {
                name: config.name.clone(),
                detail: "stdout pipe unavailable".to_owned(),
            })?;
        if let Some(stderr) = child.stderr().take() {
            spawn_stderr_drain(stderr);
        }
        let (writer_tx, writer_rx) = mpsc::unbounded_channel::<String>();
        let alive = Arc::new(AtomicBool::new(true));
        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        spawn_writer(stdin, writer_rx, Arc::clone(&alive));
        spawn_reader(
            config.name.clone(),
            stdout,
            Arc::clone(&pending),
            Arc::clone(&alive),
        );
        Ok(Self {
            server_name: config.name.clone(),
            next_id: AtomicU64::new(1),
            writer: Mutex::new(Some(writer_tx)),
            pending,
            alive,
            child: Mutex::new(Some(child)),
        })
    }

    fn send_line(&self, line: String) -> Result<(), McpError> {
        if !self.alive.load(Ordering::Acquire) {
            return Err(McpError::TransportClosed {
                name: self.server_name.clone(),
            });
        }
        let guard = self
            .writer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(sender) = guard.as_ref() else {
            return Err(McpError::TransportClosed {
                name: self.server_name.clone(),
            });
        };
        sender.send(line).map_err(|_| McpError::TransportClosed {
            name: self.server_name.clone(),
        })
    }

    fn shutdown_child(&self) {
        self.alive.store(false, Ordering::Release);
        *self
            .writer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
        fail_all_pending(&self.pending, &self.server_name);
        if let Some(mut child) = self
            .child
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
        {
            let _ = child.start_kill();
            let _ = child.wait();
        }
    }
}

#[async_trait::async_trait]
impl McpTransport for StdioMcpTransport {
    async fn request(
        &self,
        method: &str,
        params: Json,
        timeout: Duration,
        cancel: &CancellationToken,
    ) -> Result<Json, McpError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let encoded = serde_json::to_string(&payload).map_err(|error| McpError::InvalidJson {
            detail: error.to_string(),
        })?;
        let (tx, rx) = oneshot::channel();
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(id, tx);
        if let Err(error) = self.send_line(encoded) {
            self.pending
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .remove(&id);
            return Err(error);
        }
        let outcome = tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                self.pending
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .remove(&id);
                return Err(McpError::Interrupted);
            }
            result = tokio::time::timeout(timeout, rx) => result,
        };
        match outcome {
            Ok(Ok(value)) => value,
            Ok(Err(_)) => Err(McpError::TransportClosed {
                name: self.server_name.clone(),
            }),
            Err(_) => {
                self.pending
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .remove(&id);
                Err(McpError::Timeout {
                    name: self.server_name.clone(),
                    seconds: timeout.as_secs(),
                })
            }
        }
    }

    async fn notify(&self, method: &str, params: Json) -> Result<(), McpError> {
        let payload = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        let encoded = serde_json::to_string(&payload).map_err(|error| McpError::InvalidJson {
            detail: error.to_string(),
        })?;
        self.send_line(encoded)
    }

    fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    async fn close(&self) {
        self.shutdown_child();
    }
}

impl Drop for StdioMcpTransport {
    fn drop(&mut self) {
        self.shutdown_child();
    }
}

fn spawn_writer(
    mut stdin: impl Write + Send + 'static,
    mut rx: mpsc::UnboundedReceiver<String>,
    alive: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        while let Some(line) = rx.blocking_recv() {
            if stdin.write_all(line.as_bytes()).is_err()
                || stdin.write_all(b"\n").is_err()
                || stdin.flush().is_err()
            {
                break;
            }
        }
        alive.store(false, Ordering::Release);
    });
}

fn spawn_reader(
    server_name: String,
    stdout: impl Read + Send + 'static,
    pending: PendingMap,
    alive: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut line = Vec::new();
        loop {
            line.clear();
            let read = match read_bounded_line(&mut reader, &mut line, MAX_MESSAGE_BYTES) {
                Ok(0) | Err(_) => break,
                Ok(bytes) => bytes,
            };
            if read > MAX_MESSAGE_BYTES {
                fail_all_pending_with(
                    &pending,
                    &McpError::ResponseTooLarge {
                        name: server_name.clone(),
                        limit: MAX_MESSAGE_BYTES,
                    },
                );
                break;
            }
            let text = String::from_utf8_lossy(&line);
            let trimmed = text.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(message) = serde_json::from_str::<Json>(trimmed) else {
                continue;
            };
            let Some(id) = message.get("id").and_then(Json::as_u64) else {
                continue;
            };
            let sender = pending
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .remove(&id);
            if let Some(sender) = sender {
                let _ = sender.send(extract_jsonrpc_result(&server_name, &message));
            }
        }
        alive.store(false, Ordering::Release);
        fail_all_pending(&pending, &server_name);
    });
}

fn read_bounded_line(
    reader: &mut impl BufRead,
    out: &mut Vec<u8>,
    max_bytes: usize,
) -> std::io::Result<usize> {
    let mut total = 0usize;
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            return Ok(total);
        }
        if let Some(pos) = chunk.iter().position(|&byte| byte == b'\n') {
            let take = pos + 1;
            if total.saturating_add(take) > max_bytes {
                reader.consume(take);
                return Ok(max_bytes + 1);
            }
            if let Some(slice) = chunk.get(..take) {
                out.extend_from_slice(slice);
            }
            reader.consume(take);
            return Ok(total + take);
        }
        let len = chunk.len();
        if total.saturating_add(len) > max_bytes {
            reader.consume(len);
            return Ok(max_bytes + 1);
        }
        out.extend_from_slice(chunk);
        reader.consume(len);
        total += len;
    }
}

fn spawn_stderr_drain(mut stderr: impl Read + Send + 'static) {
    thread::spawn(move || {
        let mut buffer = [0u8; 4096];
        loop {
            match stderr.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
        }
    });
}

fn fail_all_pending(pending: &PendingMap, server_name: &str) {
    let waiters: Vec<oneshot::Sender<Result<Json, McpError>>> = pending
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .drain()
        .map(|(_, tx)| tx)
        .collect();
    for tx in waiters {
        let _ = tx.send(Err(McpError::TransportClosed {
            name: server_name.to_owned(),
        }));
    }
}

fn fail_all_pending_with(pending: &PendingMap, error: &McpError) {
    let message = error.to_string();
    let waiters: Vec<oneshot::Sender<Result<Json, McpError>>> = pending
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .drain()
        .map(|(_, tx)| tx)
        .collect();
    for tx in waiters {
        let _ = tx.send(Err(McpError::Protocol {
            name: "mcp".to_owned(),
            detail: message.clone(),
        }));
    }
}
