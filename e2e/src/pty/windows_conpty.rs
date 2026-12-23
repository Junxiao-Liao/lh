const DSR_CURSOR_QUERY: &[u8] = b"\x1b[6n";

#[derive(Default)]
pub(super) struct CursorQueryScanner {
    tail: Vec<u8>,
}

impl CursorQueryScanner {
    pub(super) fn count_queries(&mut self, bytes: &[u8]) -> usize {
        let mut combined = Vec::with_capacity(self.tail.len() + bytes.len());
        combined.extend_from_slice(&self.tail);
        combined.extend_from_slice(bytes);
        let mut count = 0usize;
        let carry_len = self.tail.len();
        if combined.len() >= DSR_CURSOR_QUERY.len() {
            for index in 0..=combined.len() - DSR_CURSOR_QUERY.len() {
                if &combined[index..index + DSR_CURSOR_QUERY.len()] == DSR_CURSOR_QUERY {
                    let end = index + DSR_CURSOR_QUERY.len();
                    if end > carry_len {
                        count += 1;
                    }
                }
            }
        }
        let keep = DSR_CURSOR_QUERY.len().saturating_sub(1);
        let start = combined.len().saturating_sub(keep);
        self.tail.clear();
        self.tail.extend_from_slice(&combined[start..]);
        count
    }
}

pub(super) fn format_cursor_position_reply(row_zero_based: u16, col_zero_based: u16) -> String {
    format!(
        "\x1b[{};{}R",
        row_zero_based.saturating_add(1),
        col_zero_based.saturating_add(1)
    )
}

pub(super) fn escape_raw_tail(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().min(4096));
    for &byte in bytes {
        match byte {
            b'\x1b' => out.push_str("\\x1b"),
            b'\r' => out.push_str("\\r"),
            b'\n' => out.push_str("\\n"),
            b'\t' => out.push_str("\\t"),
            b'\\' => out.push_str("\\\\"),
            0x20..=0x7e => out.push(byte as char),
            other => out.push_str(&format!("\\x{other:02x}")),
        }
    }
    out
}
