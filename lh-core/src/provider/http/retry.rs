#[derive(Clone, Copy, Debug)]
pub(crate) struct RetryPolicy {
    pub max_attempts: u32,
    pub base_ms: u64,
    pub cap_ms: u64,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: 4,
            base_ms: 500,
            cap_ms: 8000,
        }
    }
}

impl RetryPolicy {
    pub(crate) fn delay_ms(self, attempt: u32) -> u64 {
        let exponent = attempt.saturating_sub(1).min(20);
        let scaled = self.base_ms.saturating_mul(1u64 << exponent);
        scaled.min(self.cap_ms)
    }

    pub(crate) fn allows(self, attempt: u32) -> bool {
        attempt < self.max_attempts
    }
}
