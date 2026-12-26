use std::collections::VecDeque;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

#[derive(Default)]
pub(crate) struct SseParser {
    event: Option<String>,
    data: String,
    has_data: bool,
    pending: String,
    pending_without_newline: usize,
    utf8_tail: Vec<u8>,
}

impl SseParser {
    pub(crate) fn push_bytes(&mut self, bytes: &[u8], out: &mut VecDeque<SseEvent>) {
        if self.utf8_tail.is_empty() {
            self.push_utf8_slice(bytes, out);
            return;
        }
        self.utf8_tail.extend_from_slice(bytes);
        let combined = std::mem::take(&mut self.utf8_tail);
        self.push_utf8_slice(&combined, out);
    }

    pub(crate) fn unfinished_bytes(&self) -> usize {
        self.data.len() + self.pending.len()
    }

    pub(crate) fn finish_eof(&mut self, out: &mut VecDeque<SseEvent>) {
        if !self.utf8_tail.is_empty() {
            let tail = std::mem::take(&mut self.utf8_tail);
            self.pending.push_str(&String::from_utf8_lossy(&tail));
        }
        if !self.pending.is_empty() {
            let tail = std::mem::take(&mut self.pending);
            self.pending_without_newline = 0;
            let line = tail.trim_end_matches(['\n', '\r']);
            if let Some(event) =
                feed_line(&mut self.event, &mut self.data, &mut self.has_data, line)
            {
                out.push_back(event);
            }
        }
        if let Some(event) = finish_event(&mut self.event, &mut self.data, &mut self.has_data) {
            out.push_back(event);
        }
    }

    fn push_utf8_slice(&mut self, mut bytes: &[u8], out: &mut VecDeque<SseEvent>) {
        while !bytes.is_empty() {
            match std::str::from_utf8(bytes) {
                Ok(text) => {
                    self.pending.push_str(text);
                    break;
                }
                Err(error) => {
                    let valid = error.valid_up_to();
                    if valid > 0
                        && let Some(slice) = bytes.get(..valid)
                        && let Ok(prefix) = std::str::from_utf8(slice)
                    {
                        self.pending.push_str(prefix);
                    }
                    if let Some(invalid_len) = error.error_len() {
                        self.pending.push('\u{FFFD}');
                        bytes = bytes.get(valid + invalid_len..).unwrap_or(&[]);
                    } else {
                        if let Some(tail) = bytes.get(valid..) {
                            self.utf8_tail.extend_from_slice(tail);
                        }
                        break;
                    }
                }
            }
        }
        self.drain_lines(out);
    }

    fn drain_lines(&mut self, out: &mut VecDeque<SseEvent>) {
        let mut cursor = 0usize;
        let mut unsearched = self.pending_without_newline;
        while let Some(rel) = self
            .pending
            .as_bytes()
            .get(unsearched..)
            .and_then(|slice| slice.iter().position(|&byte| byte == b'\n'))
        {
            let line_end = unsearched + rel;
            let trimmed_end =
                if line_end > cursor && self.pending.as_bytes().get(line_end - 1) == Some(&b'\r') {
                    line_end - 1
                } else {
                    line_end
                };
            if let Some(line) = self.pending.get(cursor..trimmed_end)
                && let Some(event) =
                    feed_line(&mut self.event, &mut self.data, &mut self.has_data, line)
            {
                out.push_back(event);
            }
            cursor = line_end + 1;
            unsearched = cursor;
        }
        self.pending.drain(..cursor);
        self.pending_without_newline = self.pending.len();
    }
}

fn feed_line(
    event_name: &mut Option<String>,
    data: &mut String,
    has_data: &mut bool,
    line: &str,
) -> Option<SseEvent> {
    if line.is_empty() {
        return finish_event(event_name, data, has_data);
    }
    if let Some(value) = line.strip_prefix("event:") {
        *event_name = Some(value.trim().to_owned());
    } else if let Some(value) = line.strip_prefix("data:") {
        if *has_data {
            data.push('\n');
        }
        data.push_str(value.strip_prefix(' ').unwrap_or(value));
        *has_data = true;
    }
    None
}

fn finish_event(
    event_name: &mut Option<String>,
    data: &mut String,
    has_data: &mut bool,
) -> Option<SseEvent> {
    if !*has_data && event_name.is_none() {
        return None;
    }
    *has_data = false;
    Some(SseEvent {
        event: event_name.take(),
        data: std::mem::take(data),
    })
}
