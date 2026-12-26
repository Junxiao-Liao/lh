use std::{error::Error, iter::successors};

pub(super) fn is_certificate_failure(error: &reqwest::Error) -> bool {
    successors(error.source(), |&cause| cause.source())
        .any(|cause| cause.to_string().contains("invalid peer certificate"))
}

pub fn network_failure_reason(error: reqwest::Error) -> String {
    let error = error.without_url();
    let summary = error.to_string();
    let cause = successors(error.source(), |&cause| cause.source())
        .last()
        .map(ToString::to_string);
    match cause {
        Some(cause) if cause != summary => format!("{summary}: {cause}"),
        _ => summary,
    }
}
