//! The blocking HTTP boundary. `ureq` runs synchronously; a caller inside the
//! async engine runs these on a blocking thread. Non-2xx statuses are returned
//! as responses so the format layer can classify them; only transport failures
//! are errors here.

use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Read},
    time::Duration,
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
        let body = response
            .body_mut()
            .read_to_string()
            .map_err(|error| HttpError::Transport(error.to_string()))?;
        Ok(HttpResponse { status, body })
    }

    pub fn stream(&self, request: &HttpRequest) -> Result<SseStream, HttpError> {
        let response = self.execute(request)?;
        let status = response.status().as_u16();
        Ok(SseStream {
            status,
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

/// A blocking stream of server-sent events from one response.
pub struct SseStream {
    status: u16,
    reader: BufReader<Box<dyn Read + Send>>,
    parser: SseParser,
    queue: VecDeque<SseEvent>,
    done: bool,
}

impl SseStream {
    pub fn status(&self) -> u16 {
        self.status
    }

    /// Reads the whole body, for a non-streaming error response.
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
