use std::time::Duration;

pub(in crate::tools::approval) const MAX_RETRIES: usize = 3;

pub(in crate::tools::approval) fn retry_delay(retry_index: usize) -> Duration {
    Duration::from_millis(250 << retry_index.min(4))
}
