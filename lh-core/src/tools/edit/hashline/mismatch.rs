use rust_i18n::t;

use super::{
    super::strings::{
        HASHLINE_MISSING_TAG, HASHLINE_NO_CHANGE, HASHLINE_NO_SNAPSHOT, HASHLINE_OVERLAP,
        HASHLINE_RANGE, HASHLINE_STALE_TAG, HASHLINE_UNSEEN,
    },
    guards::GuardFailure,
    patch_apply::ApplyError,
};

pub(crate) fn guard_message(failure: &GuardFailure) -> String {
    match failure {
        GuardFailure::NoSnapshot { path } => t!(HASHLINE_NO_SNAPSHOT, path = path.as_str()),
        GuardFailure::MissingTag { path } => t!(HASHLINE_MISSING_TAG, path = path.as_str()),
        GuardFailure::StaleTag {
            path,
            old,
            current,
            context,
        } => t!(
            HASHLINE_STALE_TAG,
            path = path.as_str(),
            old = old.as_str(),
            current = current.as_str(),
            context = context.as_str()
        ),
        GuardFailure::Unseen {
            path,
            line,
            context,
        } => t!(
            HASHLINE_UNSEEN,
            path = path.as_str(),
            line = line,
            context = context.text.as_str()
        ),
    }
    .to_string()
}

pub(crate) fn apply_message(path: &str, error: &ApplyError) -> String {
    match error {
        ApplyError::AnchorOutOfRange { start, end, total } => t!(
            HASHLINE_RANGE,
            path = path,
            start = start,
            end = end,
            total = total
        ),
        ApplyError::Overlap { line } => t!(HASHLINE_OVERLAP, path = path, line = line),
        ApplyError::NoChange => t!(HASHLINE_NO_CHANGE, path = path),
    }
    .to_string()
}
