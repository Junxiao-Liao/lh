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

use rust_i18n::t;
use serde_json::{Value as Json, json};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::tools::ProcessTree;

use super::{
    error::McpError,
    protocol::{
        MAX_MESSAGE_BYTES, McpTransport, answer_for_server, answered_request,
        cancelled_notification, extract_jsonrpc_result,
    },
    strings::{SERVER_PROCESS_ENDED, STDIN_UNAVAILABLE, STDOUT_UNAVAILABLE},
    types::McpServerConfig,
};

type PendingMap = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Json, McpError>>>>>;

pub(super) struct StdioMcpTransport {
    server_name: String,
    next_id: AtomicU64,
    writer: Mutex<Option<mpsc::UnboundedSender<String>>>,
    pending: PendingMap,
    alive: Arc<AtomicBool>,
    processes: Mutex<Option<ProcessTree>>,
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
        let mut processes =
            ProcessTree::spawn(builder).map_err(|error| McpError::ConnectFailed {
                name: config.name.clone(),
                detail: error.to_string(),
            })?;
        let stdin = processes
            .take_stdin()
            .ok_or_else(|| McpError::ConnectFailed {
                name: config.name.clone(),
                detail: t!(STDIN_UNAVAILABLE).to_string(),
            })?;
        let stdout = processes
            .take_stdout()
            .ok_or_else(|| McpError::ConnectFailed {
                name: config.name.clone(),
                detail: t!(STDOUT_UNAVAILABLE).to_string(),
            })?;
        if let Some(stderr) = processes.take_stderr() {
            spawn_stderr_drain(stderr);
        }
        let (writer_tx, writer_rx) = mpsc::unbounded_channel::<String>();
        let alive = Arc::new(AtomicBool::new(true));
        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        spawn_writer(stdin, writer_rx, Arc::clone(&alive));
        spawn_reader(
            config.name.clone(),
            stdout,
            writer_tx.downgrade(),
            Arc::clone(&pending),
            Arc::clone(&alive),
        );
        Ok(Self {
            server_name: config.name.clone(),
            next_id: AtomicU64::new(1),
            writer: Mutex::new(Some(writer_tx)),
            pending,
            alive,
            processes: Mutex::new(Some(processes)),
        })
    }

    fn send_line(&self, line: String) -> Result<(), McpError> {
        let not_sent = || process_ended(&self.server_name, false);
        if !self.alive.load(Ordering::Acquire) {
            return Err(not_sent());
        }
        self.writer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .ok_or_else(not_sent)?
            .send(line)
            .map_err(|_| not_sent())
    }

    fn forget_request(&self, id: u64) {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&id);
    }

    fn disconnect(&self) -> Option<ProcessTree> {
        self.alive.store(false, Ordering::Release);
        *self
            .writer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
        fail_all_pending(&self.pending, &self.server_name);
        self.processes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
    }
}

#[async_trait::async_trait]
impl McpTransport for StdioMcpTransport {
    async fn request(
        &self,
        method: &str,
        params: Json,
        timeout: Option<Duration>,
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
            self.forget_request(id);
            return Err(error);
        }
        let limit = timeout.unwrap_or(Duration::MAX);
        tokio::select! {
            biased;
            () = cancel.cancelled() => {
                self.forget_request(id);
                if let Some(notification) = cancelled_notification(method, id) {
                    let _ = self.send_line(notification.to_string());
                }
                Err(McpError::Interrupted)
            }
            answer = rx => {
                answer.unwrap_or_else(|_| Err(process_ended(&self.server_name, true)))
            }
            () = tokio::time::sleep(limit) => {
                self.forget_request(id);
                Err(McpError::Timeout {
                    name: self.server_name.clone(),
                    seconds: limit.as_secs(),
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
        let processes = self.disconnect();
        let _ = tokio::task::spawn_blocking(move || drop(processes)).await;
    }
}

impl Drop for StdioMcpTransport {
    fn drop(&mut self) {
        drop(self.disconnect());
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
    writer: mpsc::WeakUnboundedSender<String>,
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
            if let Some(answer) = answer_for_server(&message)
                && let Some(writer) = writer.upgrade()
            {
                let _ = writer.send(answer.to_string());
            }
            let Some(id) = answered_request(&message) else {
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
        let _ = tx.send(Err(process_ended(server_name, true)));
    }
}

fn process_ended(server_name: &str, request_sent: bool) -> McpError {
    McpError::ConnectionLost {
        name: server_name.to_owned(),
        reason: t!(SERVER_PROCESS_ENDED).to_string(),
        request_sent,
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
