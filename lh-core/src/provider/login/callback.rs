use std::{collections::HashMap, io};

use rust_i18n::t;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    task::JoinSet,
};
use url::form_urlencoded;

use super::oauth::CALLBACK_PATH;
use crate::provider::strings::{AUTH_DENIED, CALLBACK_STATE_MISMATCH, LOGIN_COMPLETE_PAGE};

const LARGEST_REQUEST_HEAD: u64 = 64 * 1024;

#[derive(Clone, Debug, Default)]
pub(super) struct Callback {
    pub code: String,
    pub client_id: Option<String>,
    pub error: Option<String>,
}

pub(super) struct CallbackServer {
    listener: TcpListener,
    port: u16,
}

impl CallbackServer {
    pub(super) async fn bind() -> io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        Ok(Self { listener, port })
    }

    pub(super) fn port(&self) -> u16 {
        self.port
    }

    pub(super) async fn wait_for(self, state: &str) -> io::Result<Callback> {
        let mut visits = JoinSet::new();
        loop {
            tokio::select! {
                accepted = self.listener.accept() => match accepted {
                    Ok((stream, _)) => {
                        visits.spawn(receive(stream, state.to_owned()));
                    }
                    Err(error) if is_from_visitor(&error) => {}
                    Err(error) => return Err(error),
                },
                Some(visit) = visits.join_next() => {
                    if let Ok(Ok(Some(callback))) = visit {
                        return Ok(callback);
                    }
                }
            }
        }
    }
}

fn is_from_visitor(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::ConnectionAborted | io::ErrorKind::ConnectionReset
    )
}

async fn receive(mut stream: TcpStream, state: String) -> io::Result<Option<Callback>> {
    let target = read_target(&mut stream).await?;
    let parameters = target
        .strip_prefix(CALLBACK_PATH)
        .and_then(|rest| rest.strip_prefix('?'))
        .map(|query| {
            form_urlencoded::parse(query.as_bytes())
                .into_owned()
                .collect::<HashMap<String, String>>()
        });
    let Some(mut parameters) = parameters else {
        answer(&mut stream, "404 Not Found", "").await?;
        return Ok(None);
    };
    if parameters.get("state") != Some(&state) {
        answer(&mut stream, "400 Bad Request", &t!(CALLBACK_STATE_MISMATCH)).await?;
        return Ok(None);
    }
    let callback = Callback {
        code: parameters.remove("code").unwrap_or_default(),
        client_id: parameters.remove("client_id"),
        error: parameters.remove("error"),
    };
    let page = match &callback.error {
        Some(error) => t!(AUTH_DENIED, error = error.as_str()),
        None => t!(LOGIN_COMPLETE_PAGE),
    };
    let _ = answer(&mut stream, "200 OK", &page).await;
    Ok(Some(callback))
}

async fn read_target(stream: &mut TcpStream) -> io::Result<String> {
    let mut lines = BufReader::new(stream.take(LARGEST_REQUEST_HEAD)).lines();
    let request_line = lines.next_line().await?.unwrap_or_default();
    while lines
        .next_line()
        .await?
        .is_some_and(|line| !line.is_empty())
    {}
    Ok(request_line
        .split_whitespace()
        .nth(1)
        .unwrap_or_default()
        .to_owned())
}

async fn answer(stream: &mut TcpStream, status: &str, page: &str) -> io::Result<()> {
    let length = page.len();
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{page}"
    );
    stream.write_all(response.as_bytes()).await?;
    stream.shutdown().await
}
