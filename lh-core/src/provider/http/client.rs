use rust_i18n::t;
use std::{
    collections::VecDeque,
    ops::Deref,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use tokio_util::sync::CancellationToken;

use super::{
    failure_reason::network_failure_reason,
    sse::{SseEvent, SseParser},
};
use crate::provider::{ProviderError, strings::ANSWER_TOO_LARGE};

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
}

#[derive(Debug)]
pub enum HttpError {
    Transport(String),
    InvalidRequest(String),
    Cancelled,
}

impl HttpError {
    pub(crate) fn of_provider(self, provider: &str) -> ProviderError {
        match self {
            Self::Cancelled => ProviderError::cancelled(provider),
            Self::Transport(detail) => ProviderError::network(provider, detail),
            Self::InvalidRequest(detail) => ProviderError::invalid_request(provider, detail),
        }
    }
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Transport(detail) | Self::InvalidRequest(detail) => write!(
                formatter,
                "{}",
                t!(
                    crate::provider::strings::HTTP_TRANSPORT_FAILED,
                    detail = detail.as_str()
                )
            ),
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
        Self::Transport(network_failure_reason(error))
    }
}

#[derive(Clone)]
pub struct HttpClient {
    client: reqwest::Client,
}

impl Default for HttpClient {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpClient {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIME)
            .read_timeout(LONGEST_SILENCE)
            .pool_max_idle_per_host(8)
            .tcp_keepalive(Some(Duration::from_secs(30)))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { client }
    }

    pub async fn send(&self, request: &HttpRequest) -> Result<HttpResponse, HttpError> {
        let response = self.execute(request).await?;
        let status = response.status().as_u16();
        let body = Answer::new(response).read_whole().await?;
        Ok(HttpResponse { status, body })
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
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let retry_after = retry_after(&response);
        Ok(SseStream {
            status,
            content_type,
            retry_after,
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
        self.received_bytes += chunk.as_ref().map_or(0, |bytes| bytes.len());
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
    status: u16,
    content_type: Option<String>,
    retry_after: Option<Duration>,
    answer: Answer,
    parser: SseParser,
    queue: VecDeque<SseEvent>,
    done: bool,
}

impl SseStream {
    pub fn status(&self) -> u16 {
        self.status
    }

    pub fn is_json(&self) -> bool {
        self.content_type
            .as_deref()
            .is_some_and(|ct| ct.to_ascii_lowercase().contains("json"))
    }

    pub fn retry_after(&self) -> Option<Duration> {
        self.retry_after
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

fn retry_after(response: &reqwest::Response) -> Option<Duration> {
    response
        .headers()
        .get("retry-after")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| parse_retry_after(value, SystemTime::now()))
}

fn parse_retry_after(header: &str, now: SystemTime) -> Option<Duration> {
    let trimmed = header.trim();
    if let Ok(seconds) = trimmed.parse::<u64>() {
        return Some(Duration::from_secs(seconds));
    }
    let target_secs = parse_imf_fixdate_secs(trimmed)?;
    let now_secs = now.duration_since(UNIX_EPOCH).ok()?.as_secs();
    Some(Duration::from_secs(target_secs.saturating_sub(now_secs)))
}

fn parse_imf_fixdate_secs(text: &str) -> Option<u64> {
    let (_, rest) = text.split_once(',')?;
    let parts: Vec<&str> = rest.split_whitespace().collect();
    let [day, month, year, time, "GMT"] = parts.as_slice() else {
        return None;
    };
    let day: u32 = day.parse().ok()?;
    let month: u32 = match *month {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => return None,
    };
    let year: i64 = year.parse().ok()?;
    let mut time_parts = time.split(':');
    let hour: u64 = time_parts.next()?.parse().ok()?;
    let minute: u64 = time_parts.next()?.parse().ok()?;
    let second: u64 = time_parts.next()?.parse().ok()?;
    if time_parts.next().is_some()
        || day == 0
        || day > 31
        || hour >= 24
        || minute >= 60
        || second >= 60
    {
        return None;
    }
    let days = days_from_civil(year, month, day)?;
    if days < 0 {
        return None;
    }
    Some((days as u64) * 86_400 + hour * 3600 + minute * 60 + second)
}

fn days_from_civil(year: i64, month: u32, day: u32) -> Option<i64> {
    let adjusted_year = if month <= 2 { year - 1 } else { year };
    let era = if adjusted_year >= 0 {
        adjusted_year
    } else {
        adjusted_year - 399
    } / 400;
    let yoe = adjusted_year - era * 400;
    let adjusted_month = if month > 2 { month - 3 } else { month + 9 } as i64;
    let doy = (153 * adjusted_month + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}
