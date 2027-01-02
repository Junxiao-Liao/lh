use rust_i18n::t;
use std::{collections::VecDeque, ops::Deref, time::Duration};

use chrono::Utc;
use tokio_util::sync::CancellationToken;

use super::{
    build_client::build_http_client,
    failure_reason::{is_certificate_failure, network_failure_reason},
    sse::{SseEvent, SseParser},
};
use crate::provider::{
    ProviderError, ProviderErrorKind,
    resilience::{ProviderHealth, ResponseMeta},
    strings::ANSWER_TOO_LARGE,
};

const CONNECT_TIME: Duration = Duration::from_secs(30);
const LONGEST_SILENCE: Duration = Duration::from_secs(600);
const LOOKUP_TIME: Duration = Duration::from_secs(60);
const LARGEST_ANSWER_BYTES: usize = 256 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

#[derive(Clone, Debug)]
pub struct HttpRequest {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub content_type: Option<String>,
    pub body: Option<String>,
    pub total_time: Option<Duration>,
}

impl HttpRequest {
    pub fn get(url: impl Into<String>) -> Self {
        Self {
            method: Method::Get,
            url: url.into(),
            headers: Vec::new(),
            content_type: None,
            body: None,
            total_time: None,
        }
    }

    pub fn post(url: impl Into<String>, content_type: &str, body: String) -> Self {
        Self {
            method: Method::Post,
            url: url.into(),
            headers: Vec::new(),
            content_type: Some(content_type.to_owned()),
            body: Some(body),
            total_time: None,
        }
    }

    pub fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }

    pub fn within_lookup_time(mut self) -> Self {
        self.total_time = Some(LOOKUP_TIME);
        self
    }
}

#[derive(Clone, Debug)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
    pub(in crate::provider) meta: ResponseMeta,
}

#[derive(Debug)]
pub enum HttpError {
    Transport(String),
    Untrusted(String),
    InvalidRequest(String),
    Cancelled,
}

impl HttpError {
    pub(crate) fn of_provider(self, provider: &str) -> ProviderError {
        let (kind, detail) = match self {
            Self::Cancelled => return ProviderError::cancelled(provider),
            Self::Transport(detail) => (ProviderErrorKind::Network, detail),
            Self::Untrusted(detail) => (ProviderErrorKind::Untrusted, detail),
            Self::InvalidRequest(detail) => (ProviderErrorKind::InvalidRequest, detail),
        };
        ProviderError::of_kind(kind, provider, detail.as_str()).with_loggable_reason(detail)
    }
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Transport(detail) | Self::Untrusted(detail) | Self::InvalidRequest(detail) => {
                write!(
                    formatter,
                    "{}",
                    t!(
                        crate::provider::strings::HTTP_TRANSPORT_FAILED,
                        detail = detail.as_str()
                    )
                )
            }
            Self::Cancelled => write!(
                formatter,
                "{}",
                t!(crate::provider::strings::HTTP_REQUEST_CANCELLED)
            ),
        }
    }
}

impl std::error::Error for HttpError {}

impl From<reqwest::Error> for HttpError {
    fn from(error: reqwest::Error) -> Self {
        if error.is_builder() {
            return Self::InvalidRequest(network_failure_reason(error));
        }
        let refused_certificate = is_certificate_failure(&error);
        let reason = network_failure_reason(error);
        if refused_certificate {
            Self::Untrusted(reason)
        } else {
            Self::Transport(reason)
        }
    }
}

#[derive(Clone)]
pub struct HttpClient {
    client: reqwest::Client,
    health: ProviderHealth,
}

impl Default for HttpClient {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpClient {
    pub fn new() -> Self {
        let client = build_http_client(|builder| {
            builder
                .connect_timeout(CONNECT_TIME)
                .read_timeout(LONGEST_SILENCE)
                .pool_max_idle_per_host(8)
                .tcp_keepalive(Some(Duration::from_secs(30)))
        })
        .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            client,
            health: ProviderHealth::default(),
        }
    }

    pub(in crate::provider) fn health(&self) -> &ProviderHealth {
        &self.health
    }

    pub async fn send(&self, request: &HttpRequest) -> Result<HttpResponse, HttpError> {
        let response = self.execute(request).await?;
        let meta = response_meta(&response);
        let body = Answer::new(response).read_whole().await?;
        Ok(HttpResponse {
            status: meta.status,
            body,
            meta,
        })
    }

    pub async fn stream(
        &self,
        request: &HttpRequest,
        cancel: &CancellationToken,
    ) -> Result<SseStream, HttpError> {
        let response = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(HttpError::Cancelled),
            response = self.execute(request) => response?,
        };
        let meta = response_meta(&response);
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        Ok(SseStream {
            meta,
            content_type,
            answer: Answer::new(response),
            parser: SseParser::default(),
            queue: VecDeque::new(),
            done: false,
        })
    }

    async fn execute(&self, request: &HttpRequest) -> Result<reqwest::Response, HttpError> {
        let mut builder = match request.method {
            Method::Get => self.client.get(&request.url),
            Method::Post => self.client.post(&request.url),
        };
        for (name, value) in &request.headers {
            builder = builder.header(name.as_str(), value.as_str());
        }
        if let Some(content_type) = &request.content_type {
            builder = builder.header(reqwest::header::CONTENT_TYPE, content_type.as_str());
        }
        if let Some(body) = &request.body {
            builder = builder.body(body.clone());
        }
        if let Some(total_time) = request.total_time {
            builder = builder.timeout(total_time);
        }
        builder.send().await.map_err(HttpError::from)
    }
}

struct Answer {
    response: reqwest::Response,
    received_bytes: usize,
}

impl Answer {
    fn new(response: reqwest::Response) -> Self {
        Self {
            response,
            received_bytes: 0,
        }
    }

    async fn next_chunk(&mut self) -> Result<Option<impl Deref<Target = [u8]>>, HttpError> {
        let chunk = self.response.chunk().await?;
        self.received_bytes += chunk.as_ref().map_or(0, tokio_util::bytes::Bytes::len);
        if self.received_bytes > LARGEST_ANSWER_BYTES {
            return Err(HttpError::InvalidRequest(t!(ANSWER_TOO_LARGE).to_string()));
        }
        Ok(chunk)
    }

    async fn read_whole(mut self) -> Result<String, HttpError> {
        let mut body = Vec::new();
        while let Some(chunk) = self.next_chunk().await? {
            body.extend_from_slice(&chunk);
        }
        Ok(String::from_utf8_lossy(&body).into_owned())
    }
}

pub struct SseStream {
    meta: ResponseMeta,
    content_type: Option<String>,
    answer: Answer,
    parser: SseParser,
    queue: VecDeque<SseEvent>,
    done: bool,
}

impl SseStream {
    pub(in crate::provider) fn meta(&self) -> &ResponseMeta {
        &self.meta
    }

    pub fn is_json(&self) -> bool {
        self.content_type
            .as_deref()
            .is_some_and(|ct| ct.to_ascii_lowercase().contains("json"))
    }

    pub async fn read_body(self, cancel: &CancellationToken) -> Result<String, HttpError> {
        tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(HttpError::Cancelled),
            body = self.answer.read_whole() => body,
        }
    }

    pub async fn next_event(
        &mut self,
        cancel: &CancellationToken,
    ) -> Option<Result<SseEvent, HttpError>> {
        loop {
            if let Some(event) = self.queue.pop_front() {
                return Some(Ok(event));
            }
            if self.done {
                return None;
            }
            let chunk = tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    self.done = true;
                    return Some(Err(HttpError::Cancelled));
                }
                chunk = self.answer.next_chunk() => chunk,
            };
            match chunk {
                Ok(Some(bytes)) => self.parser.push_bytes(&bytes, &mut self.queue),
                Ok(None) => {
                    self.done = true;
                    self.parser.finish_eof(&mut self.queue);
                }
                Err(error) => {
                    self.done = true;
                    return Some(Err(error));
                }
            }
        }
    }
}

fn response_meta(response: &reqwest::Response) -> ResponseMeta {
    ResponseMeta::read(response.status().as_u16(), response.headers(), Utc::now())
}
