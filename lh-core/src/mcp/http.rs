use std::{
    collections::VecDeque,
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use reqwest::StatusCode;
use rust_i18n::t;
use serde_json::{Value as Json, json};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::provider::{CredentialStore, SseEvent, SseParser, network_failure_reason};

use super::{
    error::McpError,
    protocol::{
        MAX_MESSAGE_BYTES, McpTransport, answer_for_server, answered_request,
        extract_jsonrpc_result,
    },
    secrets::McpServerSecrets,
    strings::{ANSWER_ENDED_EARLY, HTTP_REDIRECT_BLOCKED, HTTP_STATUS},
    types::McpServerConfig,
};

const SHORT_REQUEST_TIME: Duration = Duration::from_secs(10);

static HTTP_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

fn shared_http_client() -> &'static reqwest::Client {
    HTTP_CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(20))
            .pool_max_idle_per_host(4)
            .tcp_keepalive(Some(Duration::from_secs(30)))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

pub(super) struct HttpMcpTransport {
    server_name: String,
    url: String,
    headers: Vec<(String, String)>,
    redacted_secrets: Vec<String>,
    session_id: Mutex<Option<String>>,
    next_id: AtomicU64,
    has_been_accepted: AtomicBool,
    alive: AtomicBool,
}

impl HttpMcpTransport {
    pub(super) async fn connect(
        config: &McpServerConfig,
        credentials: &CredentialStore,
    ) -> Result<Self, McpError> {
        let url = config.url.clone().ok_or_else(|| McpError::InvalidUrl {
            name: config.name.clone(),
        })?;
        let secrets = McpServerSecrets::new(credentials.clone());
        let mut headers = Vec::with_capacity(config.headers.len());
        let mut redacted_secrets = Vec::new();
        for (name, template) in &config.headers {
            let resolved = secrets.resolve_header(&config.name, template).await?;
            headers.push((name.clone(), resolved.value));
            redacted_secrets.extend(resolved.secrets);
        }
        Ok(Self {
            server_name: config.name.clone(),
            url,
            headers,
            redacted_secrets,
            session_id: Mutex::new(None),
            next_id: AtomicU64::new(1),
            has_been_accepted: AtomicBool::new(false),
            alive: AtomicBool::new(true),
        })
    }

    fn redact(&self, text: &str) -> String {
        let mut out = text.to_owned();
        for secret in &self.redacted_secrets {
            out = out.replace(secret, "<redacted>");
        }
        out
    }

    fn explain_failure(&self, error: reqwest::Error, timeout: Duration) -> McpError {
        let name = self.server_name.clone();
        let never_connected = error.is_builder() || error.is_connect();
        if !never_connected && error.is_timeout() {
            return McpError::Timeout {
                name,
                seconds: timeout.as_secs(),
            };
        }
        let reason = self.redact(&network_failure_reason(error));
        if never_connected {
            McpError::ConnectFailed {
                name,
                detail: reason,
            }
        } else {
            McpError::ConnectionLost {
                name,
                reason,
                request_sent: true,
            }
        }
    }

    async fn explain_refusal(
        &self,
        status: StatusCode,
        body: String,
        had_session: bool,
    ) -> McpError {
        let name = self.server_name.clone();
        let was_accepted_before = match status {
            StatusCode::NOT_FOUND => had_session,
            StatusCode::UNAUTHORIZED => self.has_been_accepted.load(Ordering::Acquire),
            _ => false,
        };
        if was_accepted_before {
            *self.session_id.lock().await = None;
            McpError::SessionRejected {
                name,
                status: status.as_u16(),
                body,
            }
        } else {
            let detail = t!(
                HTTP_STATUS,
                name = name.as_str(),
                status = status.as_u16().to_string(),
                body = body.as_str()
            )
            .to_string();
            McpError::Protocol { name, detail }
        }
    }

    async fn post(
        &self,
        body: &Json,
        timeout: Duration,
        cancel: &CancellationToken,
    ) -> Result<reqwest::Response, McpError> {
        let mut req = shared_http_client()
            .post(&self.url)
            .timeout(timeout)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .json(body);
        for (name, value) in &self.headers {
            req = req.header(name.as_str(), value.as_str());
        }
        let session_id = self.session_id.lock().await.clone();
        if let Some(session_id) = &session_id {
            req = req.header("Mcp-Session-Id", session_id);
        }
        let response = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(McpError::Interrupted),
            response = req.send() => {
                response.map_err(|error| self.explain_failure(error, timeout))?
            }
        };
        let status = response.status();
        if status.is_redirection() {
            return Err(McpError::Protocol {
                name: self.server_name.clone(),
                detail: t!(HTTP_REDIRECT_BLOCKED, name = self.server_name.as_str()).to_string(),
            });
        }
        if !status.is_success() {
            let body_bytes = self
                .read_bounded_body(response, 8192, timeout, cancel)
                .await
                .unwrap_or_default();
            let body = self.redact(&String::from_utf8_lossy(&body_bytes));
            return Err(self
                .explain_refusal(status, body, session_id.is_some())
                .await);
        }
        self.has_been_accepted.store(true, Ordering::Release);
        if let Some(sid) = response
            .headers()
            .get("mcp-session-id")
            .and_then(|value| value.to_str().ok())
            .filter(|text| !text.is_empty())
        {
            *self.session_id.lock().await = Some(sid.to_owned());
        }
        Ok(response)
    }

    async fn read_answer(
        &self,
        response: reqwest::Response,
        request_id: u64,
        timeout: Duration,
        cancel: &CancellationToken,
    ) -> Result<Json, McpError> {
        if matches!(
            response.status(),
            StatusCode::ACCEPTED | StatusCode::NO_CONTENT
        ) {
            return Err(McpError::MissingResult {
                name: self.server_name.clone(),
            });
        }
        let is_event_stream = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .is_some_and(|kind| kind.to_ascii_lowercase().contains("text/event-stream"));
        let message = if is_event_stream {
            self.read_sse_response(response, request_id, timeout, cancel)
                .await?
        } else {
            let bytes = self
                .read_bounded_body(response, MAX_MESSAGE_BYTES, timeout, cancel)
                .await?;
            serde_json::from_slice(&bytes).map_err(|error| McpError::JsonParse {
                name: self.server_name.clone(),
                detail: self.redact(&error.to_string()),
            })?
        };
        extract_jsonrpc_result(&self.server_name, &message)
    }

    async fn next_chunk(
        &self,
        response: &mut reqwest::Response,
        timeout: Duration,
        cancel: &CancellationToken,
    ) -> Result<Option<impl AsRef<[u8]>>, McpError> {
        tokio::select! {
            biased;
            () = cancel.cancelled() => Err(McpError::Interrupted),
            chunk = response.chunk() => {
                chunk.map_err(|error| self.explain_failure(error, timeout))
            }
        }
    }

    async fn read_bounded_body(
        &self,
        mut response: reqwest::Response,
        limit: usize,
        timeout: Duration,
        cancel: &CancellationToken,
    ) -> Result<Vec<u8>, McpError> {
        let mut out = Vec::new();
        while let Some(chunk) = self.next_chunk(&mut response, timeout, cancel).await? {
            let chunk = chunk.as_ref();
            if out.len().saturating_add(chunk.len()) > limit {
                return Err(McpError::ResponseTooLarge {
                    name: self.server_name.clone(),
                    limit,
                });
            }
            out.extend_from_slice(chunk);
        }
        Ok(out)
    }

    async fn read_sse_response(
        &self,
        mut response: reqwest::Response,
        target_id: u64,
        timeout: Duration,
        cancel: &CancellationToken,
    ) -> Result<Json, McpError> {
        let mut parser = SseParser::default();
        let mut events = VecDeque::new();
        let mut total_bytes = 0usize;
        while let Some(chunk) = self.next_chunk(&mut response, timeout, cancel).await? {
            let chunk = chunk.as_ref();
            total_bytes = total_bytes.saturating_add(chunk.len());
            if total_bytes > MAX_MESSAGE_BYTES {
                return Err(McpError::ResponseTooLarge {
                    name: self.server_name.clone(),
                    limit: MAX_MESSAGE_BYTES,
                });
            }
            parser.push_bytes(chunk, &mut events);
            if let Some(answer) = self.take_answer(&mut events, target_id, cancel).await {
                return Ok(answer);
            }
        }
        parser.finish_eof(&mut events);
        self.take_answer(&mut events, target_id, cancel)
            .await
            .ok_or_else(|| McpError::ConnectionLost {
                name: self.server_name.clone(),
                reason: t!(ANSWER_ENDED_EARLY).to_string(),
                request_sent: true,
            })
    }

    async fn take_answer(
        &self,
        events: &mut VecDeque<SseEvent>,
        target_id: u64,
        cancel: &CancellationToken,
    ) -> Option<Json> {
        let messages = events
            .drain(..)
            .filter_map(|event| serde_json::from_str::<Json>(&event.data).ok());
        for message in messages {
            if answered_request(&message) == Some(target_id) {
                return Some(message);
            }
            if let Some(answer) = answer_for_server(&message) {
                let _ = self.post(&answer, SHORT_REQUEST_TIME, cancel).await;
            }
        }
        None
    }
}

#[async_trait::async_trait]
impl McpTransport for HttpMcpTransport {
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
        let response = self.post(&payload, timeout, cancel).await?;
        self.read_answer(response, id, timeout, cancel).await
    }

    async fn notify(&self, method: &str, params: Json) -> Result<(), McpError> {
        let payload = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        self.post(&payload, SHORT_REQUEST_TIME, &CancellationToken::new())
            .await
            .map(drop)
    }

    fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    async fn close(&self) {
        self.alive.store(false, Ordering::Release);
        let session_id = self.session_id.lock().await.take();
        if let Some(session_id) = session_id {
            let mut req = shared_http_client()
                .delete(&self.url)
                .timeout(Duration::from_secs(5))
                .header("Mcp-Session-Id", session_id);
            for (name, value) in &self.headers {
                req = req.header(name.as_str(), value.as_str());
            }
            let _ = req.send().await;
        }
    }
}
