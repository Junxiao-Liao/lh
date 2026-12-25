use std::{
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use rust_i18n::t;
use serde_json::{Value as Json, json};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::{
    entry_tree::EntryOrdinal,
    provider::{Credential, CredentialStore},
    store::TimestampMs,
    tools::{Action, Approver, Decision, EgressAction, ExecutionLocation},
};

use super::{
    error::McpError,
    protocol::{MAX_MESSAGE_BYTES, McpTransport, extract_jsonrpc_result},
    strings::{HTTP_REDIRECT_BLOCKED, HTTP_STATUS},
    types::McpServerConfig,
};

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
    alive: AtomicBool,
}

impl HttpMcpTransport {
    pub(super) async fn connect(
        config: &McpServerConfig,
        credentials: &CredentialStore,
        approver: Option<Approver<'_>>,
        call_entry: EntryOrdinal,
        now: TimestampMs,
        cancel: &CancellationToken,
    ) -> Result<Self, McpError> {
        let url = config
            .url
            .as_deref()
            .filter(|url| !url.trim().is_empty())
            .ok_or_else(|| McpError::InvalidUrl {
                name: config.name.clone(),
            })?
            .to_owned();
        let parsed = url::Url::parse(&url).map_err(|_| McpError::InvalidUrl {
            name: config.name.clone(),
        })?;
        let host = parsed
            .host_str()
            .map(|h| h.to_ascii_lowercase())
            .ok_or_else(|| McpError::InvalidUrl {
                name: config.name.clone(),
            })?;
        if let Some(approver) = approver {
            let action = Action::Egress(EgressAction {
                host: host.clone(),
                command: Some(format!("MCP HTTP {url}")),
                location: ExecutionLocation::Host,
            });
            let decision = tokio::select! {
                biased;
                _ = cancel.cancelled() => return Err(McpError::Interrupted),
                decision = approver.authorize(&action, call_entry, now, cancel) => decision,
            };
            if let Decision::Denied { reason } = decision {
                return Err(McpError::EgressDenied { host, reason });
            }
        }
        let mut headers = Vec::with_capacity(config.headers.len());
        let mut redacted_secrets = Vec::new();
        for (name, template) in &config.headers {
            let resolved =
                resolve_header_value(&config.name, template, credentials, &mut redacted_secrets)
                    .await?;
            headers.push((name.clone(), resolved));
        }
        Ok(Self {
            server_name: config.name.clone(),
            url,
            headers,
            redacted_secrets,
            session_id: Mutex::new(None),
            next_id: AtomicU64::new(1),
            alive: AtomicBool::new(true),
        })
    }

    fn redact(&self, text: &str) -> String {
        let mut out = text.to_owned();
        for secret in &self.redacted_secrets {
            if !secret.is_empty() {
                out = out.replace(secret, "<redacted>");
            }
        }
        out
    }

    async fn send_post(
        &self,
        body: &Json,
        expected_id: Option<u64>,
        timeout: Duration,
        cancel: &CancellationToken,
    ) -> Result<Option<Json>, McpError> {
        let mut req = shared_http_client()
            .post(&self.url)
            .timeout(timeout)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .json(body);
        for (name, value) in &self.headers {
            req = req.header(name.as_str(), value.as_str());
        }
        if let Some(session_id) = self.session_id.lock().await.as_deref() {
            req = req.header("Mcp-Session-Id", session_id);
        }
        let response = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(McpError::Interrupted),
            response = req.send() => response.map_err(|error| McpError::ConnectFailed {
                name: self.server_name.clone(),
                detail: self.redact(&error.to_string()),
            })?,
        };
        let status = response.status();
        if status.is_redirection() {
            return Err(McpError::Protocol {
                name: self.server_name.clone(),
                detail: t!(HTTP_REDIRECT_BLOCKED, name = self.server_name.as_str()).to_string(),
            });
        }
        if let Some(sid) = response
            .headers()
            .get("mcp-session-id")
            .and_then(|value| value.to_str().ok())
            .filter(|text| !text.is_empty())
        {
            *self.session_id.lock().await = Some(sid.to_owned());
        }
        if !status.is_success() {
            let body_bytes = read_bounded_body(response, 8192, cancel)
                .await
                .unwrap_or_default();
            let snippet = self.redact(&String::from_utf8_lossy(&body_bytes));
            return Err(McpError::Protocol {
                name: self.server_name.clone(),
                detail: t!(
                    HTTP_STATUS,
                    name = self.server_name.as_str(),
                    status = status.as_u16().to_string(),
                    body = snippet.as_str()
                )
                .to_string(),
            });
        }
        let Some(target_id) = expected_id else {
            return Ok(None);
        };
        if status == reqwest::StatusCode::ACCEPTED || status == reqwest::StatusCode::NO_CONTENT {
            return Err(McpError::MissingResult {
                name: self.server_name.clone(),
            });
        }
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        if content_type.contains("text/event-stream") {
            let message = read_sse_response(response, target_id, &self.server_name, cancel).await?;
            Ok(Some(extract_jsonrpc_result(&self.server_name, &message)?))
        } else {
            let bytes = read_bounded_body(response, MAX_MESSAGE_BYTES, cancel).await?;
            let message: Json =
                serde_json::from_slice(&bytes).map_err(|error| McpError::JsonParse {
                    name: self.server_name.clone(),
                    detail: self.redact(&error.to_string()),
                })?;
            Ok(Some(extract_jsonrpc_result(&self.server_name, &message)?))
        }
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
        match self.send_post(&payload, Some(id), timeout, cancel).await? {
            Some(result) => Ok(result),
            None => Err(McpError::MissingResult {
                name: self.server_name.clone(),
            }),
        }
    }

    async fn notify(&self, method: &str, params: Json) -> Result<(), McpError> {
        let payload = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        let cancel = CancellationToken::new();
        let _ = self
            .send_post(&payload, None, Duration::from_secs(10), &cancel)
            .await?;
        Ok(())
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

async fn read_bounded_body(
    mut response: reqwest::Response,
    limit: usize,
    cancel: &CancellationToken,
) -> Result<Vec<u8>, McpError> {
    let mut out = Vec::new();
    loop {
        let chunk = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(McpError::Interrupted),
            chunk = response.chunk() => chunk.map_err(|error| McpError::Protocol {
                name: "http".to_owned(),
                detail: error.to_string(),
            })?,
        };
        let Some(chunk) = chunk else {
            break;
        };
        if out.len().saturating_add(chunk.len()) > limit {
            return Err(McpError::ResponseTooLarge {
                name: "http".to_owned(),
                limit,
            });
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

async fn read_sse_response(
    mut response: reqwest::Response,
    target_id: u64,
    server_name: &str,
    cancel: &CancellationToken,
) -> Result<Json, McpError> {
    let mut buffer = String::new();
    let mut data_lines = Vec::<String>::new();
    let mut total_bytes = 0usize;
    loop {
        let chunk = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(McpError::Interrupted),
            chunk = response.chunk() => chunk.map_err(|error| McpError::Protocol {
                name: server_name.to_owned(),
                detail: error.to_string(),
            })?,
        };
        let Some(chunk) = chunk else {
            break;
        };
        total_bytes = total_bytes.saturating_add(chunk.len());
        if total_bytes > MAX_MESSAGE_BYTES {
            return Err(McpError::ResponseTooLarge {
                name: server_name.to_owned(),
                limit: MAX_MESSAGE_BYTES,
            });
        }
        buffer.push_str(&String::from_utf8_lossy(&chunk));
        while let Some(pos) = buffer.find('\n') {
            let line = buffer[..pos].trim_end_matches('\r').to_owned();
            buffer.drain(..=pos);
            if line.is_empty() {
                if !data_lines.is_empty() {
                    let joined = data_lines.join("\n");
                    data_lines.clear();
                    if let Ok(value) = serde_json::from_str::<Json>(&joined)
                        && value.get("id").and_then(Json::as_u64) == Some(target_id)
                    {
                        return Ok(value);
                    }
                }
            } else if let Some(rest) = line.strip_prefix("data:") {
                data_lines.push(rest.trim_start().to_owned());
            }
        }
    }
    if !data_lines.is_empty() {
        let joined = data_lines.join("\n");
        if let Ok(value) = serde_json::from_str::<Json>(&joined)
            && value.get("id").and_then(Json::as_u64) == Some(target_id)
        {
            return Ok(value);
        }
    }
    Err(McpError::MissingResult {
        name: server_name.to_owned(),
    })
}

async fn resolve_header_value(
    server_name: &str,
    template: &str,
    credentials: &CredentialStore,
    redacted: &mut Vec<String>,
) -> Result<String, McpError> {
    let mut output = String::with_capacity(template.len());
    let mut rest = template;
    while !rest.is_empty() {
        let next_secret = rest.find("{{secret:");
        let next_env = rest.find("${");
        match (next_secret, next_env) {
            (Some(s), Some(e)) if s <= e => {
                output.push_str(&rest[..s]);
                let after = &rest[s + "{{secret:".len()..];
                let Some(end) = after.find("}}") else {
                    return Err(McpError::SecretUnclosed);
                };
                let secret_name = after[..end].trim();
                let value = resolve_secret(server_name, secret_name, credentials).await?;
                if !value.is_empty() && !redacted.contains(&value) {
                    redacted.push(value.clone());
                }
                output.push_str(&value);
                rest = &after[end + 2..];
            }
            (Some(s), None) => {
                output.push_str(&rest[..s]);
                let after = &rest[s + "{{secret:".len()..];
                let Some(end) = after.find("}}") else {
                    return Err(McpError::SecretUnclosed);
                };
                let secret_name = after[..end].trim();
                let value = resolve_secret(server_name, secret_name, credentials).await?;
                if !value.is_empty() && !redacted.contains(&value) {
                    redacted.push(value.clone());
                }
                output.push_str(&value);
                rest = &after[end + 2..];
            }
            (_, Some(e)) => {
                output.push_str(&rest[..e]);
                let after = &rest[e + "${".len()..];
                let Some(end) = after.find('}') else {
                    return Err(McpError::SecretUnclosed);
                };
                let env_name = after[..end].trim();
                let value = std::env::var(env_name)
                    .ok()
                    .filter(|val| !val.is_empty())
                    .ok_or_else(|| McpError::SecretInvalidEnv {
                        env: env_name.to_owned(),
                    })?;
                if !redacted.contains(&value) {
                    redacted.push(value.clone());
                }
                output.push_str(&value);
                rest = &after[end + 1..];
            }
            (None, None) => {
                output.push_str(rest);
                break;
            }
        }
    }
    Ok(output)
}

async fn resolve_secret(
    server_name: &str,
    secret_name: &str,
    credentials: &CredentialStore,
) -> Result<String, McpError> {
    let provider_id = format!("mcp:{server_name}");
    if let Ok(Some(Credential::ApiKey { api_key })) =
        credentials.get(&provider_id, secret_name).await
    {
        return Ok(api_key.expose().to_owned());
    }
    if let Ok(Some(Credential::ApiKey { api_key })) = credentials.get("ext:mcp", secret_name).await
    {
        return Ok(api_key.expose().to_owned());
    }
    let env_name = format!(
        "LH_SECRET_MCP_{}_{}",
        server_name.to_ascii_uppercase().replace('-', "_"),
        secret_name.to_ascii_uppercase().replace('-', "_")
    );
    if let Ok(value) = std::env::var(&env_name)
        && !value.is_empty()
    {
        return Ok(value);
    }
    Err(McpError::SecretNotConfigured {
        server: server_name.to_owned(),
        secret: secret_name.to_owned(),
        env: env_name,
    })
}
