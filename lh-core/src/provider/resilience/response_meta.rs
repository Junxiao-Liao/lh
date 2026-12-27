use std::time::Duration;

use chrono::{DateTime, Utc};
use reqwest::header::HeaderMap;
use serde_json::Value;

const FIRST_UNIX_MILLISECOND_VALUE: f64 = 1e12;
const FIRST_UNIX_SECOND_VALUE: f64 = 1e9;
const STATUSES_OF_A_REACHED_LIMIT: [u16; 2] = [429, 529];
const REQUEST_ID_HEADERS: [&str; 3] = ["x-request-id", "request-id", "cf-ray"];
const LIMITS: [(&str, &str); 6] = [
    (
        "x-ratelimit-remaining-requests",
        "x-ratelimit-reset-requests",
    ),
    ("x-ratelimit-remaining-tokens", "x-ratelimit-reset-tokens"),
    (
        "anthropic-ratelimit-requests-remaining",
        "anthropic-ratelimit-requests-reset",
    ),
    (
        "anthropic-ratelimit-tokens-remaining",
        "anthropic-ratelimit-tokens-reset",
    ),
    (
        "anthropic-ratelimit-input-tokens-remaining",
        "anthropic-ratelimit-input-tokens-reset",
    ),
    (
        "anthropic-ratelimit-output-tokens-remaining",
        "anthropic-ratelimit-output-tokens-reset",
    ),
];

#[derive(Clone, Debug, Default)]
pub(crate) struct ResponseMeta {
    pub status: u16,
    pub retry_after: Option<Duration>,
    pub request_id: Option<String>,
}

impl ResponseMeta {
    pub(crate) fn read(status: u16, headers: &HeaderMap, now: DateTime<Utc>) -> Self {
        let header = |name: &str| {
            let value = headers.get(name)?;
            value.to_str().ok()
        };
        Self {
            status,
            retry_after: wait_asked_for(&header, now).or_else(|| {
                STATUSES_OF_A_REACHED_LIMIT
                    .contains(&status)
                    .then(|| wait_until_limits_reset(&header, now))
                    .flatten()
            }),
            request_id: REQUEST_ID_HEADERS
                .into_iter()
                .find_map(header)
                .map(str::to_owned),
        }
    }
}

fn wait_asked_for<'a>(
    header: &impl Fn(&str) -> Option<&'a str>,
    now: DateTime<Utc>,
) -> Option<Duration> {
    header("retry-after-ms")
        .and_then(|value| value.trim().parse::<f64>().ok())
        .and_then(|milliseconds| seconds(milliseconds / 1000.0))
        .or_else(|| header("retry-after").and_then(|value| time_until(value, now)))
}

fn wait_until_limits_reset<'a>(
    header: &impl Fn(&str) -> Option<&'a str>,
    now: DateTime<Utc>,
) -> Option<Duration> {
    let reset = |name: &str| {
        let value = header(name)?;
        time_until(value, now)
    };
    LIMITS
        .into_iter()
        .filter(|(remaining, _)| header(remaining).is_some_and(is_used_up))
        .filter_map(|(_, name)| reset(name))
        .max()
        .or_else(|| reset("x-ratelimit-reset"))
}

fn is_used_up(remaining: &str) -> bool {
    remaining
        .trim()
        .parse::<f64>()
        .is_ok_and(|left| left <= 0.0)
}

pub(super) fn wait_named_in_body(body: &Value, now: DateTime<Utc>) -> Option<Duration> {
    let until_reset = body
        .pointer("/error/resets_in_seconds")
        .and_then(Value::as_f64)
        .and_then(seconds);
    let retry_delay = || {
        body.pointer("/error/details")?
            .as_array()?
            .iter()
            .find_map(|detail| detail.get("retryDelay")?.as_str())
            .and_then(|delay| time_until(delay, now))
    };
    let forwarded_header = || {
        let (_, value) = body
            .pointer("/error/metadata/headers")?
            .as_object()?
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("x-ratelimit-reset"))?;
        match value {
            Value::String(text) => time_until(text, now),
            other => time_until(&other.to_string(), now),
        }
    };
    until_reset.or_else(retry_delay).or_else(forwarded_header)
}

fn time_until(value: &str, now: DateTime<Utc>) -> Option<Duration> {
    let value = value.trim();
    if let Ok(number) = value.parse::<f64>() {
        let now_ms = now.timestamp_millis() as f64;
        return match number {
            _ if number >= FIRST_UNIX_MILLISECOND_VALUE && number < u64::MAX as f64 => {
                seconds((number - now_ms).max(0.0) / 1000.0)
            }
            _ if (FIRST_UNIX_SECOND_VALUE..FIRST_UNIX_MILLISECOND_VALUE).contains(&number) => {
                seconds((number - now_ms / 1000.0).max(0.0))
            }
            _ => seconds(number),
        };
    }
    time_with_units(value).or_else(|| {
        DateTime::parse_from_rfc3339(value)
            .or_else(|_| DateTime::parse_from_rfc2822(value))
            .ok()
            .map(|moment| (moment.to_utc() - now).to_std().unwrap_or_default())
    })
}

fn time_with_units(value: &str) -> Option<Duration> {
    let mut rest = value;
    let mut total = Duration::ZERO;
    while !rest.is_empty() {
        let digits =
            rest.find(|character: char| !character.is_ascii_digit() && character != '.')?;
        let (amount, after_amount) = rest.split_at(digits);
        let letters = after_amount
            .find(|character: char| !character.is_ascii_alphabetic())
            .unwrap_or(after_amount.len());
        let (unit, after_unit) = after_amount.split_at(letters);
        let unit_seconds = match unit {
            "ms" => 0.001,
            "s" => 1.0,
            "m" => 60.0,
            "h" => 3600.0,
            "d" => 86_400.0,
            _ => return None,
        };
        total = total.saturating_add(seconds(amount.parse::<f64>().ok()? * unit_seconds)?);
        rest = after_unit;
    }
    (!value.is_empty()).then_some(total)
}

fn seconds(seconds: f64) -> Option<Duration> {
    match Duration::try_from_secs_f64(seconds) {
        Ok(duration) => Some(duration),
        Err(_) => (seconds > 0.0).then_some(Duration::MAX),
    }
}
