use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Command, Stdio},
    sync::{
        Arc, Mutex, OnceLock,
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
        cancelled_notification, extract_jsonrpc_result, says_that_tools_changed,
    },
    server_stderr::ServerStderr,
    strings::{
        SERVER_PROCESS_ENDED, SERVER_PROCESS_ENDED_AFTER, STDIN_UNAVAILABLE, STDOUT_UNAVAILABLE,
    },
    types::McpServerConfig,
};

type PendingMap = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Json, McpError>>>>>;

pub(super) struct StdioMcpTransport {
    server_name: String,
    next_id: AtomicU64,
    writer: Mutex<Option<mpsc::UnboundedSender<String>>>,
    pending: PendingMap,
    alive: Arc<AtomicBool>,
    tools_changed: Arc<AtomicBool>,
    end_reason: Arc<OnceLock<String>>,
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
        let stderr = ServerStderr::read_from(processes.take_stderr(), config);
        let (writer_tx, writer_rx) = mpsc::unbounded_channel::<String>();
        let alive = Arc::new(AtomicBool::new(true));
        let tools_changed = Arc::<AtomicBool>::default();
        let end_reason = Arc::new(OnceLock::new());
        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        spawn_writer(stdin, writer_rx, Arc::clone(&alive));
        spawn_reader(
            ServerOutput {
                server_name: config.name.clone(),
                writer: writer_tx.downgrade(),
                pending: Arc::clone(&pending),
                alive: Arc::clone(&alive),
                tools_changed: Arc::clone(&tools_changed),
                end_reason: Arc::clone(&end_reason),
                stderr,
            },
            stdout,
        );
        Ok(Self {
            server_name: config.name.clone(),
            next_id: AtomicU64::new(1),
            writer: Mutex::new(Some(writer_tx)),
            pending,
            alive,
            tools_changed,
            end_reason,
            processes: Mutex::new(Some(processes)),
        })
    }

    fn send_line(&self, line: String) -> Result<(), McpError> {
        let not_sent = || self.process_ended(false);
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

    fn process_ended(&self, request_sent: bool) -> McpError {
        process_ended(&self.server_name, &self.end_reason, request_sent)
    }

    fn disconnect(&self) -> Option<ProcessTree> {
        self.alive.store(false, Ordering::Release);
        *self
            .writer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
        fail_all_pending(&self.pending, || self.process_ended(true));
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
                answer.unwrap_or_else(|_| Err(self.process_ended(true)))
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

    fn tools_changed(&self) -> &AtomicBool {
        &self.tools_changed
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

struct ServerOutput {
    server_name: String,
    writer: mpsc::WeakUnboundedSender<String>,
    pending: PendingMap,
    alive: Arc<AtomicBool>,
    tools_changed: Arc<AtomicBool>,
    end_reason: Arc<OnceLock<String>>,
    stderr: ServerStderr,
}

impl ServerOutput {
    fn read_messages(&self, stdout: impl Read) {
        let mut reader = BufReader::new(stdout);
        let mut line = Vec::new();
        loop {
            line.clear();
            let read = match read_bounded_line(&mut reader, &mut line, MAX_MESSAGE_BYTES) {
                Ok(0) | Err(_) => return,
                Ok(bytes) => bytes,
            };
            if read > MAX_MESSAGE_BYTES {
                fail_all_pending(&self.pending, || McpError::ResponseTooLarge {
                    name: self.server_name.clone(),
                    limit: MAX_MESSAGE_BYTES,
                });
                return;
            }
            if let Ok(message) = serde_json::from_str::<Json>(&String::from_utf8_lossy(&line)) {
                self.handle_message(&message);
            }
        }
    }

    fn handle_message(&self, message: &Json) {
        if let Some(answer) = answer_for_server(message)
            && let Some(writer) = self.writer.upgrade()
        {
            let _ = writer.send(answer.to_string());
        }
        if says_that_tools_changed(message) {
            self.tools_changed.store(true, Ordering::Release);
        }
        let Some(id) = answered_request(message) else {
            return;
        };
        let sender = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&id);
        if let Some(sender) = sender {
            let _ = sender.send(extract_jsonrpc_result(&self.server_name, message));
        }
    }

    fn end(&self) {
        let printed = self.stderr.text_at_the_end();
        if !printed.is_empty() {
            let _ = self
                .end_reason
                .set(t!(SERVER_PROCESS_ENDED_AFTER, output = printed).to_string());
        }
        self.alive.store(false, Ordering::Release);
        fail_all_pending(&self.pending, || {
            process_ended(&self.server_name, &self.end_reason, true)
        });
    }
}

fn spawn_reader(output: ServerOutput, stdout: impl Read + Send + 'static) {
    thread::spawn(move || {
        output.read_messages(stdout);
        output.end();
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

fn fail_all_pending(pending: &PendingMap, error: impl Fn() -> McpError) {
    let waiting = std::mem::take(
        &mut *pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
    );
    for waiter in waiting.into_values() {
        let _ = waiter.send(Err(error()));
    }
}

fn process_ended(server_name: &str, end_reason: &OnceLock<String>, request_sent: bool) -> McpError {
    McpError::ConnectionLost {
        name: server_name.to_owned(),
        reason: end_reason
            .get()
            .cloned()
            .unwrap_or_else(|| t!(SERVER_PROCESS_ENDED).to_string()),
        request_sent,
    }
}
