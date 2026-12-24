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
        self.window_starts_mid_line = self.window.get(drop.saturating_sub(1)) != Some(&b'\n');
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
