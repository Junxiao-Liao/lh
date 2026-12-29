use std::{
    io::{self, Write},
    thread,
    time::Duration,
};

const DSR_CURSOR_QUERY: &[u8] = b"\x1b[6n";
const PASTE_START: &str = "\x1b[200~";
const PASTE_END: &str = "\x1b[201~";
const PAUSE_BETWEEN_KEYS: Duration = Duration::from_millis(70);
const PAUSE_AFTER_A_PASTE: Duration = Duration::from_millis(400);
const KEYS_IN_THE_WINDOWS_FORMAT: [(&str, &str); 4] = [
    ("\x1b\r", "\x1b[13;28;13;1;2;1_\x1b[13;28;13;0;2;1_"),
    ("\x1b[127;5u", "\x1b[8;14;127;1;8;1_\x1b[8;14;127;0;8;1_"),
    ("\x1b[127;3u", "\x1b[8;14;8;1;2;1_\x1b[8;14;8;0;2;1_"),
    ("\x1b[122;6u", "\x1b[90;44;26;1;24;1_\x1b[90;44;26;0;24;1_"),
];

pub(super) fn write_like_a_windows_terminal(writer: &mut impl Write, data: &str) -> io::Result<()> {
    for part in data.split_inclusive(PASTE_END) {
        let (typed, pasted) = part.split_once(PASTE_START).unwrap_or((part, ""));
        let typed = KEYS_IN_THE_WINDOWS_FORMAT
            .iter()
            .fold(typed.to_owned(), |typed, (key, windows)| {
                typed.replace(key, windows)
            });
        for key_run in typed.split_inclusive(['\r', '\t']) {
            let text = key_run.trim_end_matches(['\r', '\t']);
            write_at_once(writer, text)?;
            write_at_once(writer, &key_run[text.len()..])?;
        }
        if !pasted.is_empty() {
            write_at_once(writer, pasted.trim_end_matches(PASTE_END))?;
            thread::sleep(PAUSE_AFTER_A_PASTE);
        }
    }
    Ok(())
}

fn write_at_once(writer: &mut impl Write, keys: &str) -> io::Result<()> {
    if keys.is_empty() {
        return Ok(());
    }
    writer.write_all(keys.as_bytes())?;
    writer.flush()?;
    thread::sleep(PAUSE_BETWEEN_KEYS);
    Ok(())
}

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
