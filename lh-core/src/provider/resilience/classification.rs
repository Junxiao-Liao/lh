use chrono::Utc;
use rust_i18n::t;
use serde_json::Value;

use super::{
    named_errors::{
        error_names, is_general, names_context_overflow, names_long_quota, names_missing_credit,
        status_and_name, status_in_body, status_of_names,
    },
    response_meta::{ResponseMeta, wait_named_in_body},
};
use crate::provider::{
    ProviderError, ProviderErrorKind,
    formats::error_text,
    strings::{REQUEST_ID, STREAM_ERROR},
};

const STATUS_OF_UNNAMED_FAILURE: u16 = 500;
const STATUS_OF_TOO_LARGE_REQUEST: u16 = 413;

pub(crate) fn classify_status(provider: &str, status: u16, body: &str) -> ProviderError {
    let meta = ResponseMeta {
        status,
        ..ResponseMeta::default()
    };
    classify_response(provider, &meta, body)
}

pub(crate) fn classify_response(provider: &str, meta: &ResponseMeta, body: &str) -> ProviderError {
    let status = meta.status;
    let said = error_text(body);
    let value = error_object(serde_json::from_str(body).unwrap_or_default());
    let names = error_names(&value);
    let named = status_of_names(&names)
        .filter(|named| status != STATUS_OF_TOO_LARGE_REQUEST && !is_general(*named));
    let kind = kind_of(named.unwrap_or(status), &names, &said);
    let detail = match said.trim() {
        "" => format!("HTTP {status}"),
        _ => format!("HTTP {status}: {said}"),
    };
    let detail = match &meta.request_id {
        Some(id) => t!(REQUEST_ID, detail = detail, id = id).to_string(),
        None => detail,
    };
    ProviderError::of_kind(kind, provider, detail)
        .with_loggable_reason(status_and_name(Some(status), &names))
        .with_retry_after(
            meta.retry_after
                .or_else(|| wait_named_in_body(&value, Utc::now())),
        )
}

pub(crate) fn read_frame(provider: &str, data: &str) -> Result<Value, ProviderError> {
    let value = serde_json::from_str(data)
        .map_err(|error| ProviderError::network(provider, error.to_string()))?;
    refuse_embedded_error(provider, value)
}

pub(crate) fn read_answer(provider: &str, body: &str) -> Result<Value, ProviderError> {
    let value = serde_json::from_str(body)
        .map_err(|error| ProviderError::invalid_request(provider, error.to_string()))?;
    refuse_embedded_error(provider, value)
}

fn refuse_embedded_error(provider: &str, value: Value) -> Result<Value, ProviderError> {
    match embedded_error(&value) {
        Some(error) => Err(classify_embedded_error(provider, &error)),
        None => Ok(value),
    }
}

fn embedded_error(value: &Value) -> Option<Value> {
    let nested = ["/error", "/response/error", "/choices/0/error"]
        .into_iter()
        .filter_map(|place| value.pointer(place))
        .find(|error| {
            error.as_object().is_some_and(|fields| !fields.is_empty())
                || error.as_str().is_some_and(|text| !text.is_empty())
        });
    match (nested, value.get("type").and_then(Value::as_str)) {
        (Some(error), _) => Some(serde_json::json!({ "error": error })),
        (None, Some("error" | "response.failed")) => Some(
            serde_json::json!({ "error": { "code": value.get("code"), "message": value.get("message") } }),
        ),
        _ => None,
    }
}

fn classify_embedded_error(provider: &str, value: &Value) -> ProviderError {
    let said = match value.get("error") {
        Some(Value::String(text)) => text.clone(),
        _ if value
            .pointer("/error/message")
            .is_some_and(Value::is_string) =>
        {
            error_text(&value.to_string())
        }
        _ => t!(STREAM_ERROR).to_string(),
    };
    let names = error_names(value);
    let named = status_of_names(&names);
    let status = named
        .filter(|named| !is_general(*named))
        .or_else(|| status_in_body(value))
        .or(named)
        .unwrap_or(STATUS_OF_UNNAMED_FAILURE);
    ProviderError::of_kind(kind_of(status, &names, &said), provider, said)
        .with_loggable_reason(status_and_name(status_in_body(value), &names))
        .with_retry_after(wait_named_in_body(value, Utc::now()))
}

fn error_object(value: Value) -> Value {
    match value {
        Value::Array(items) => items.into_iter().next().unwrap_or_default(),
        other => other,
    }
}

fn kind_of(status: u16, names: &[String], said: &str) -> ProviderErrorKind {
    let may_be_overflow = matches!(status, 400 | STATUS_OF_TOO_LARGE_REQUEST | 422 | 500..);
    if status == STATUS_OF_TOO_LARGE_REQUEST
        || (may_be_overflow && names_context_overflow(names, said))
    {
        return ProviderErrorKind::ContextLengthExceeded;
    }
    if status == 400 && rejects_replayed_reasoning(said) {
        return ProviderErrorKind::RejectedReasoning;
    }
    if names_missing_credit(said) {
        return ProviderErrorKind::Credit;
    }
    match status {
        401 => ProviderErrorKind::Authentication,
        402 => ProviderErrorKind::Credit,
        403 => ProviderErrorKind::Forbidden,
        404 => ProviderErrorKind::ModelNotFound,
        429 if names_long_quota(said) => ProviderErrorKind::Quota,
        429 => ProviderErrorKind::RateLimited,
        501 | 505 => ProviderErrorKind::Unsupported,
        529 => ProviderErrorKind::Overloaded,
        408 | 409 | 425 | 499 | 500.. => ProviderErrorKind::Outage,
        _ => ProviderErrorKind::InvalidRequest,
    }
}

fn rejects_replayed_reasoning(said: &str) -> bool {
    let lowered = said.to_ascii_lowercase();
    lowered.contains("signature") && lowered.contains("thinking")
}
