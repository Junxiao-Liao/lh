use std::time::Duration;

pub(super) const MAX_RETRIES: usize = 3;

pub(super) fn retry_delay(retry_index: usize) -> Duration {
    Duration::from_millis(250 << retry_index.min(4))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_delays_double_and_the_count_is_bounded() {
        assert_eq!(retry_delay(0), Duration::from_millis(250));
        assert_eq!(retry_delay(1), Duration::from_millis(500));
        assert_eq!(retry_delay(2), Duration::from_millis(1000));
        assert_eq!(MAX_RETRIES, 3);
    }
}