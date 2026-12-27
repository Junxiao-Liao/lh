use std::{
    io::Read,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};

use super::types::McpServerConfig;

const KEPT_BYTES: usize = 4 * 1024;
const SHORTEST_HIDDEN_VALUE: usize = 4;
const LONGEST_WAIT_FOR_THE_END: Duration = Duration::from_millis(500);

pub(super) struct ServerStderr {
    last_bytes: Arc<Mutex<Vec<u8>>>,
    closed: mpsc::Receiver<()>,
    hidden_values: Vec<String>,
}

impl ServerStderr {
    pub(super) fn read_from(
        stderr: Option<impl Read + Send + 'static>,
        config: &McpServerConfig,
    ) -> Self {
        let last_bytes = Arc::<Mutex<Vec<u8>>>::default();
        let (still_open, closed) = mpsc::channel();
        if let Some(stderr) = stderr {
            let last_bytes = Arc::clone(&last_bytes);
            thread::spawn(move || {
                keep_last_bytes(stderr, &last_bytes);
                drop(still_open);
            });
        }
        Self {
            last_bytes,
            closed,
            hidden_values: hidden_values(config),
        }
    }

    pub(super) fn text_at_the_end(&self) -> String {
        let _ = self.closed.recv_timeout(LONGEST_WAIT_FOR_THE_END);
        let bytes = self
            .last_bytes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let text = String::from_utf8_lossy(&bytes);
        let complete_lines = if bytes.len() > KEPT_BYTES {
            text.split_once(['\n', '\r']).map_or("", |(_, rest)| rest)
        } else {
            &text
        };
        self.hidden_values
            .iter()
            .fold(complete_lines.to_owned(), |text, value| {
                text.replace(value, "***")
            })
            .trim()
            .to_owned()
    }
}

fn keep_last_bytes(mut stderr: impl Read, last_bytes: &Mutex<Vec<u8>>) {
    let mut buffer = [0u8; KEPT_BYTES];
    while let Ok(read) = stderr.read(&mut buffer)
        && read > 0
    {
        let mut kept = last_bytes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        kept.extend(buffer.iter().take(read));
        let surplus = kept.len().saturating_sub(KEPT_BYTES + 1);
        kept.drain(..surplus);
    }
}

fn hidden_values(config: &McpServerConfig) -> Vec<String> {
    let mut values: Vec<String> = config
        .env
        .values()
        .chain(config.headers.values())
        .flat_map(|value| value.lines().chain([value.as_str()]))
        .map(|value| value.trim().to_owned())
        .filter(|value| value.len() >= SHORTEST_HIDDEN_VALUE)
        .collect();
    values.sort_by_key(|value| std::cmp::Reverse(value.len()));
    values.dedup();
    values
}
