use std::time::Duration;

pub(super) const MAX_RETRIES: usize = 3;

pub(super) fn retry_delay(retry_index: usize) -> Duration {
    Duration::from_millis(250 << retry_index.min(4))
}
