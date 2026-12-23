use rust_i18n::t;
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    thread,
    time::{Duration, Instant},
};

use url::form_urlencoded;

#[derive(Clone, Debug, Default)]
pub(super) struct Callback {
    pub code: String,
    pub state: String,
    pub client_id: Option<String>,
    pub error: Option<String>,
}

pub(super) struct CallbackServer {
    listener: TcpListener,
    port: u16,
}

impl CallbackServer {
    pub(super) fn bind() -> Result<Self, String> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|error| error.to_string())?;
        let port = listener
            .local_addr()
            .map_err(|error| error.to_string())?
            .port();
        Ok(Self { listener, port })
    }

    pub(super) fn port(&self) -> u16 {
        self.port
    }

    pub(super) fn wait(self, timeout: Duration) -> Result<Callback, String> {
        self.listener
            .set_nonblocking(true)
            .map_err(|error| error.to_string())?;
        let deadline = Instant::now() + timeout;
        let (mut stream, _) = loop {
            match self.listener.accept() {
                Ok(pair) => break pair,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        return Err(
                            t!(crate::provider::strings::LOGIN_CALLBACK_TIMEOUT).to_string()
                        );
                    }
                    thread::sleep(Duration::from_millis(50));
                }
                Err(error) => return Err(error.to_string()),
            }
        };

        stream
            .set_nonblocking(false)
            .map_err(|error| error.to_string())?;

        let mut request_line = String::new();
        BufReader::new(&stream)
            .read_line(&mut request_line)
            .map_err(|error| error.to_string())?;
        let path = request_line
            .split_whitespace()
            .nth(1)
            .ok_or_else(|| t!(crate::provider::strings::LOGIN_CALLBACK_MALFORMED).to_string())?;
        let query = path.split_once('?').map_or("", |(_, query)| query);
        let params: std::collections::HashMap<String, String> =
            form_urlencoded::parse(query.as_bytes())
                .into_owned()
                .collect();

        let body = t!(crate::provider::strings::LOGIN_COMPLETE_PAGE).to_string();
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(response.as_bytes());
        let _ = stream.flush();

        Ok(Callback {
            code: params.get("code").cloned().unwrap_or_default(),
            state: params.get("state").cloned().unwrap_or_default(),
            client_id: params.get("client_id").cloned(),
            error: params.get("error").cloned(),
        })
    }
}
