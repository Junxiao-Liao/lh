use std::time::Duration;

use lh_core::api::cpu_profile::{DEFAULT_CPU_PROFILE_SECONDS, LONGEST_CPU_PROFILE_SECONDS};
use rust_i18n::t;

use super::strings;

pub fn parse_seconds(text: &str) -> Result<Duration, String> {
    let text = text.trim();
    let seconds = if text.is_empty() {
        Some(DEFAULT_CPU_PROFILE_SECONDS)
    } else {
        text.parse().ok()
    };
    seconds
        .filter(|seconds| (1..=LONGEST_CPU_PROFILE_SECONDS).contains(seconds))
        .map(Duration::from_secs)
        .ok_or_else(|| {
            t!(
                strings::INVALID_SECONDS,
                value = text,
                longest = LONGEST_CPU_PROFILE_SECONDS
            )
            .to_string()
        })
}
