use super::output_bounds::OutputLimits;

pub struct OutputTail {
    limits: OutputLimits,
    window: Vec<u8>,
    window_starts_mid_line: bool,
    total_bytes: u64,
    total_newlines: u64,
    ends_with_open_line: bool,
}

impl OutputTail {
    pub fn new(limits: OutputLimits) -> Self {
        Self {
            limits,
            window: Vec::new(),
            window_starts_mid_line: false,
            total_bytes: 0,
            total_newlines: 0,
            ends_with_open_line: false,
        }
    }

    pub fn append(&mut self, chunk: &[u8]) {
        let Some(last) = chunk.last() else {
            return;
        };
        self.total_bytes += chunk.len() as u64;
        self.total_newlines += chunk.iter().filter(|&&byte| byte == b'\n').count() as u64;
        self.ends_with_open_line = *last != b'\n';
        self.window.extend_from_slice(chunk);
    }

    pub fn trim(&mut self) {
        let Some(max_bytes) = usize::try_from(self.limits.max_bytes).ok() else {
            return;
        };
        if self.window.len() <= max_bytes {
            return;
        }
        let drop = self.window.len() - max_bytes;
        self.window_starts_mid_line = self.window[drop - 1] != b'\n';
        self.window.drain(0..drop);
    }

    pub fn needs_spool(&self) -> bool {
        self.total_bytes > self.limits.max_bytes || self.total_lines() > self.limits.max_lines
    }

    pub fn total_lines(&self) -> u64 {
        self.total_newlines + u64::from(self.ends_with_open_line)
    }

    pub fn window(&self) -> &[u8] {
        &self.window
    }

    pub fn window_starts_mid_line(&self) -> bool {
        self.window_starts_mid_line
    }

    pub fn total_bytes(&self) -> u64 {
        self.total_bytes
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn limits(max_lines: u64, max_bytes: u64) -> OutputLimits {
        OutputLimits {
            max_lines,
            max_bytes,
        }
    }

    #[test]
    fn counts_lines_and_bytes_across_chunks() {
        let mut tail = OutputTail::new(limits(10, 100));
        tail.append(b"ab\ncd");
        tail.append(b"\nef\n");
        assert_eq!(tail.total_bytes(), 9);
        assert_eq!(tail.total_lines(), 3);
        assert_eq!(tail.window(), b"ab\ncd\nef\n");
        assert!(!tail.window_starts_mid_line());
        assert!(!tail.needs_spool());
    }

    #[test]
    fn open_line_counts_as_one_line() {
        let mut tail = OutputTail::new(limits(10, 100));
        tail.append(b"abc");
        assert_eq!(tail.total_lines(), 1);
        tail.append(b"\n");
        assert_eq!(tail.total_lines(), 1);
        tail.append(b"x");
        assert_eq!(tail.total_lines(), 2);
    }

    #[test]
    fn trim_keeps_the_last_max_bytes_and_marks_a_mid_line_start() {
        let mut tail = OutputTail::new(limits(10, 5));
        tail.append(b"one\ntwo\nthree\n");
        assert!(tail.needs_spool());
        tail.trim();
        assert_eq!(tail.window(), b"hree\n");
        assert!(tail.window_starts_mid_line());
        assert_eq!(tail.total_bytes(), 14);
        assert_eq!(tail.total_lines(), 3);
    }

    #[test]
    fn trim_at_a_newline_keeps_whole_lines() {
        let mut tail = OutputTail::new(limits(10, 9));
        tail.append(b"four\nfive\n");
        tail.trim();
        assert_eq!(tail.window(), b"our\nfive\n");
        assert!(tail.window_starts_mid_line());
        tail.append(b"six\n");
        tail.trim();
        assert_eq!(tail.window(), b"five\nsix\n");
        assert!(!tail.window_starts_mid_line());
    }

    #[test]
    fn line_overflow_signals_the_spool_before_the_byte_limit() {
        let mut tail = OutputTail::new(limits(2, 1000));
        tail.append(b"a\nb\nc\n");
        assert!(tail.needs_spool());
        tail.trim();
        assert_eq!(tail.window(), b"a\nb\nc\n");
    }
}
