//! Centralized retry/backoff policy. The delay is deterministic capped
//! exponential backoff; the caller adds jitter and decides whether an error is
//! retryable. A second authentication failure is never retried blindly — the
//! request layer refreshes once and then surfaces the failure.

#[derive(Clone, Copy, Debug)]
pub struct RetryPolicy {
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
    /// The backoff delay before retry `attempt` (1-based): base * 2^(attempt-1),
    /// capped.
    pub fn delay_ms(self, attempt: u32) -> u64 {
        let exponent = attempt.saturating_sub(1).min(20);
        let scaled = self.base_ms.saturating_mul(1u64 << exponent);
        scaled.min(self.cap_ms)
    }

    pub fn allows(self, attempt: u32) -> bool {
        attempt < self.max_attempts
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn backoff_doubles_and_caps() {
        let policy = RetryPolicy::default();
        assert_eq!(policy.delay_ms(1), 500);
        assert_eq!(policy.delay_ms(2), 1000);
        assert_eq!(policy.delay_ms(3), 2000);
        assert_eq!(policy.delay_ms(4), 4000);
        assert_eq!(policy.delay_ms(5), 8000);
        assert_eq!(policy.delay_ms(50), 8000);
        assert!(policy.allows(1));
        assert!(!policy.allows(4));
    }
}
