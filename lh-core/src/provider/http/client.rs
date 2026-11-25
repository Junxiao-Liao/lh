use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Read},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use super::sse::{SseEvent, SseParser};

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
}

impl HttpRequest {
    pub fn get(url: impl Into<String>) -> Self {
        Self {
            method: Method::Get,
            url: url.into(),
            headers: Vec::new(),
            content_type: None,
            body: None,
        }
    }

    pub fn post(url: impl Into<String>, content_type: &str, body: String) -> Self {
        Self {
            method: Method::Post,
            url: url.into(),
            headers: Vec::new(),
            content_type: Some(content_type.to_owned()),
            body: Some(body),
        }
    }

    pub fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }
}

#[derive(Clone, Debug)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
    pub retry_after_ms: Option<u64>,
}

#[derive(Debug)]
pub enum HttpError {
    Transport(String),
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Transport(detail) => write!(formatter, "http transport failed: {detail}"),
        }
    }
}

impl std::error::Error for HttpError {}

#[derive(Clone)]
pub struct HttpClient {
    agent: ureq::Agent,
}

impl Default for HttpClient {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpClient {
    pub fn new() -> Self {
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(300)))
            .build();
        Self {
            agent: ureq::Agent::new_with_config(config),
        }
    }

    pub fn send(&self, request: &HttpRequest) -> Result<HttpResponse, HttpError> {
        let mut response = self.execute(request)?;
        let status = response.status().as_u16();
        let retry_after_ms = response
            .headers()
            .get("retry-after")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| parse_retry_after_ms(value, SystemTime::now()));
        let body = response
            .body_mut()
            .read_to_string()
            .map_err(|error| HttpError::Transport(error.to_string()))?;
        Ok(HttpResponse {
            status,
            body,
            retry_after_ms,
        })
    }

    pub fn stream(&self, request: &HttpRequest) -> Result<SseStream, HttpError> {
        let response = self.execute(request)?;
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let retry_after_ms = response
            .headers()
            .get("retry-after")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| parse_retry_after_ms(value, SystemTime::now()));
        Ok(SseStream {
            status,
            content_type,
            retry_after_ms,
            reader: BufReader::new(
                Box::new(response.into_body().into_reader()) as Box<dyn Read + Send>
            ),
            parser: SseParser::default(),
            queue: VecDeque::new(),
            done: false,
        })
    }

    fn execute(
        &self,
        request: &HttpRequest,
    ) -> Result<ureq::http::Response<ureq::Body>, HttpError> {
        let result = match request.method {
            Method::Get => {
                let mut builder = self.agent.get(&request.url);
                for (name, value) in &request.headers {
                    builder = builder.header(name.as_str(), value.as_str());
                }
                builder.call()
            }
            Method::Post => {
                let mut builder = self.agent.post(&request.url);
                for (name, value) in &request.headers {
                    builder = builder.header(name.as_str(), value.as_str());
                }
                if let Some(content_type) = &request.content_type {
                    builder = builder.content_type(content_type);
                }
                match &request.body {
                    Some(body) => builder.send(body.as_str()),
                    None => builder.send_empty(),
                }
            }
        };
        result.map_err(|error| HttpError::Transport(error.to_string()))
    }
}

pub struct SseStream {
    status: u16,
    content_type: Option<String>,
    retry_after_ms: Option<u64>,
    reader: BufReader<Box<dyn Read + Send>>,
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

    pub fn retry_after_ms(&self) -> Option<u64> {
        self.retry_after_ms
    }

    pub fn read_body(mut self) -> Result<String, HttpError> {
        let mut body = String::new();
        self.reader
            .read_to_string(&mut body)
            .map_err(|error| HttpError::Transport(error.to_string()))?;
        Ok(body)
    }

    pub fn next_event(&mut self) -> Option<Result<SseEvent, HttpError>> {
        loop {
            if let Some(event) = self.queue.pop_front() {
                return Some(Ok(event));
            }
            if self.done {
                return None;
            }
            let mut line = String::new();
            match self.reader.read_line(&mut line) {
                Ok(0) => self.done = true,
                Ok(_) => self.queue.extend(self.parser.push(&line)),
                Err(error) => {
                    self.done = true;
                    return Some(Err(HttpError::Transport(error.to_string())));
                }
            }
        }
    }
}

pub(crate) fn parse_retry_after_ms(header: &str, now: SystemTime) -> Option<u64> {
    let trimmed = header.trim();
    if let Ok(seconds) = trimmed.parse::<u64>() {
        return Some(seconds.saturating_mul(1000));
    }
    let target_secs = parse_imf_fixdate_secs(trimmed)?;
    let now_secs = now.duration_since(UNIX_EPOCH).ok()?.as_secs();
    Some(target_secs.saturating_sub(now_secs).saturating_mul(1000))
}

fn parse_imf_fixdate_secs(text: &str) -> Option<u64> {
    let (_, rest) = text.split_once(',')?;
    let parts: Vec<&str> = rest.split_whitespace().collect();
    if parts.len() != 5 || parts[4] != "GMT" {
        return None;
    }
    let day: u32 = parts[0].parse().ok()?;
    let month: u32 = match parts[1] {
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
    let year: i64 = parts[2].parse().ok()?;
    let mut time_parts = parts[3].split(':');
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn parses_retry_after_seconds_and_http_date() {
        let now = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        assert_eq!(parse_retry_after_ms("3", now), Some(3000));
        assert_eq!(parse_retry_after_ms("0", now), Some(0));
        let date = parse_retry_after_ms("Tue, 14 Nov 2023 22:13:30 GMT", now);
        assert_eq!(date, Some(10_000));
        assert_eq!(parse_retry_after_ms("invalid", now), None);
    }
}
