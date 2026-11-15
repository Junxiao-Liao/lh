//! The loopback OAuth callback. Binds `127.0.0.1` on an ephemeral port, accepts
//! one request, parses the query and shuts down — no listener is left behind.

use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    thread,
    time::{Duration, Instant},
};

use url::form_urlencoded;

#[derive(Clone, Debug, Default)]
pub struct Callback {
    pub code: String,
    pub state: String,
    pub client_id: Option<String>,
    pub error: Option<String>,
}

pub struct CallbackServer {
    listener: TcpListener,
    port: u16,
}

impl CallbackServer {
    pub fn bind() -> Result<Self, String> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|error| error.to_string())?;
        let port = listener
            .local_addr()
            .map_err(|error| error.to_string())?
            .port();
        Ok(Self { listener, port })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Waits for the single callback request, responds, and drops the listener.
    pub fn wait(self, timeout: Duration) -> Result<Callback, String> {
        self.listener
            .set_nonblocking(true)
            .map_err(|error| error.to_string())?;
        let deadline = Instant::now() + timeout;
        let (mut stream, _) = loop {
            match self.listener.accept() {
                Ok(pair) => break pair,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        return Err("login callback timed out".to_owned());
                    }
                    thread::sleep(Duration::from_millis(50));
                }
                Err(error) => return Err(error.to_string()),
            }
        };

        let mut request_line = String::new();
        BufReader::new(&stream)
            .read_line(&mut request_line)
            .map_err(|error| error.to_string())?;
        let path = request_line
            .split_whitespace()
            .nth(1)
            .ok_or_else(|| "malformed callback request".to_owned())?;
        let query = path.split_once('?').map(|(_, query)| query).unwrap_or("");
        let params: std::collections::HashMap<String, String> =
            form_urlencoded::parse(query.as_bytes())
                .into_owned()
                .collect();

        let body = "lh login complete. You can close this window.";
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
