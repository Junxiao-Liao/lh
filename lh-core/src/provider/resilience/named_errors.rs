use serde_json::Value;

const LONGEST_ERROR_NAME: usize = 64;
const CREDIT_WORDING: [&str; 4] = [
    "credit balance is too low",
    "insufficient balance",
    "insufficient credits",
    "insufficient_quota",
];
const LONG_QUOTA_WORDING: [&str; 7] = [
    "per day", "per-day", "perday", "per_day", "daily", "weekly", "monthly",
];
const SHORT_QUOTA_WORDING: [&str; 5] = ["minute", "per-min", "per_min", "/min", "per second"];
const CONTEXT_WORDING: [&str; 24] = [
    "context_length_exceeded",
    "prompt is too long",
    "prompt too long",
    "prompt_too_long",
    "maximum context length",
    "maximum prompt length",
    "maximum input length",
    "exceed context limit",
    "exceeds the maximum number of tokens",
    "input token count exceeds",
    "input is too long",
    "input tokens exceed",
    "too many tokens",
    "too many input tokens",
    "request too large",
    "model_context_window_exceeded",
    "exceeds the available context size",
    "exceed_context_size",
    "contextwindowexceeded",
    "longer than the model's context",
    "reduce the length of the messages",
    "reduce the length of the input",
    "max_total_tokens",
    "range of input length should be",
];

pub(super) fn error_names(body: &Value) -> Vec<String> {
    let details = body
        .pointer("/error/details")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|detail| detail.get("reason"));
    [
        "/error/code",
        "/error/type",
        "/error/status",
        "/code",
        "/type",
    ]
    .into_iter()
    .filter_map(|place| body.pointer(place))
    .chain(details)
    .filter_map(Value::as_str)
    .map(str::to_ascii_lowercase)
    .collect()
}

pub(super) fn status_and_name(status: Option<u16>, names: &[String]) -> String {
    let status = status.map(|status| format!("HTTP {status}"));
    let name = names.iter().find(|name| is_plain_name(name)).cloned();
    [status, name]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_plain_name(name: &str) -> bool {
    (1..=LONGEST_ERROR_NAME).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
}

pub(super) fn status_in_body(body: &Value) -> Option<u16> {
    ["/error/code", "/error/status", "/code"]
        .into_iter()
        .filter_map(|place| body.pointer(place))
        .find_map(|value| {
            value.as_u64().or_else(|| {
                let text = value.as_str()?;
                text.parse().ok()
            })
        })
        .and_then(|status| u16::try_from(status).ok())
        .filter(|status| (400..600).contains(status))
}

pub(super) fn status_of_names(names: &[String]) -> Option<u16> {
    let statuses = || names.iter().filter_map(|name| status_of_name(name));
    statuses()
        .find(|status| !is_general(*status))
        .or_else(|| statuses().next())
}

pub(super) fn is_general(status: u16) -> bool {
    matches!(status, 400 | 500)
}

fn status_of_name(name: &str) -> Option<u16> {
    Some(match name {
        "authentication_error"
        | "invalid_api_key"
        | "api_key_invalid"
        | "token_expired"
        | "unauthenticated" => 401,
        "insufficient_quota" | "usage_not_included" => 402,
        name if name.starts_with("billing") => 402,
        "permission_error" | "permission_denied" => 403,
        "not_found_error" | "model_not_found" | "deploymentnotfound" | "not_found" => 404,
        "request_too_large" | "payload_too_large" => 413,
        "rate_limit_error" | "rate_limit_exceeded" | "resource_exhausted" | "too_many_requests" => {
            429
        }
        "unavailable" => 503,
        "timeout_error" | "deadline_exceeded" => 504,
        "overloaded_error" | "engine_overloaded" | "slow_down" => 529,
        "api_error" | "server_error" | "internal" => 500,
        "invalid_request_error" | "invalid_argument" | "invalid_prompt" => 400,
        _ => return None,
    })
}

pub(super) fn names_missing_credit(detail: &str) -> bool {
    contains_any(detail, &CREDIT_WORDING)
}

pub(super) fn names_long_quota(detail: &str) -> bool {
    contains_any(detail, &LONG_QUOTA_WORDING) && !names_short_quota(detail)
}

pub(super) fn names_short_quota(detail: &str) -> bool {
    contains_any(detail, &SHORT_QUOTA_WORDING)
}

pub(super) fn names_context_overflow(names: &[String], detail: &str) -> bool {
    names.iter().any(|name| {
        matches!(
            name.as_str(),
            "context_length_exceeded"
                | "context_window_exceeded"
                | "model_context_window_exceeded"
                | "max_tokens_exceeded"
                | "tokens_exceeded"
                | "prompt_too_long"
                | "string_above_max_length"
                | "exceed_context_size_error"
        )
    }) || contains_any(detail, &CONTEXT_WORDING)
        || names_exceeded_window(&detail.to_ascii_lowercase())
}

fn names_exceeded_window(lowered: &str) -> bool {
    let exceeded = lowered.contains("exceed");
    let over = exceeded || lowered.contains("limit") || lowered.contains("overflow");
    (lowered.contains("context window") && over)
        || (lowered.contains("context length") && exceeded)
        || (lowered.contains("token limit") && exceeded)
}

fn contains_any(text: &str, wordings: &[&str]) -> bool {
    let lowered = text.to_ascii_lowercase();
    wordings.iter().any(|wording| lowered.contains(wording))
}
