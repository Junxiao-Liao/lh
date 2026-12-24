use rust_i18n::t;

use super::strings::{
    EDIT_DUPLICATE, EDIT_NO_CHANGE, EDIT_NOT_FOUND, EDIT_OVERLAP, EDIT_SPAN_RANGE,
    EDIT_SPAN_RANGE_FALLBACK,
};
use crate::tools::files::lines;

const SPAN_LINE_CAP: usize = 40;
const SPAN_BYTE_CAP: usize = 2000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Replacement {
    pub old_text: String,
    pub new_text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ExactError {
    NotFound { index: usize, span: FreshSpan },
    Duplicate { index: usize, count: usize },
    Overlap { first: usize, second: usize },
    NoChange,
    WholeFileUnread,
}

impl ExactError {
    pub(super) fn message(&self, path: &str) -> String {
        match self {
            Self::NotFound { index, span } => t!(
                EDIT_NOT_FOUND,
                index = index + 1,
                path = path,
                label = span_label(span).as_str(),
                span = span.body.as_str()
            ),
            Self::Duplicate { index, count } => {
                t!(
                    EDIT_DUPLICATE,
                    index = index + 1,
                    count = count,
                    path = path
                )
            }
            Self::Overlap { first, second } => {
                t!(
                    EDIT_OVERLAP,
                    first = first + 1,
                    second = second + 1,
                    path = path
                )
            }
            Self::NoChange => t!(EDIT_NO_CHANGE, path = path),
            Self::WholeFileUnread => t!(super::super::strings::WHOLE_FILE_UNREAD, path = path),
        }
        .to_string()
    }
}

pub(super) fn resolve(
    text: &str,
    replacements: &[Replacement],
    whole_file_read: bool,
) -> Result<String, ExactError> {
    let mut spans: Vec<(usize, usize, usize)> = Vec::new();
    for (index, replacement) in replacements.iter().enumerate() {
        let old = normalize_target(&replacement.old_text);
        if old == text && !whole_file_read {
            return Err(ExactError::WholeFileUnread);
        }
        let mut positions = occurrences(text, &old);
        if positions.is_empty()
            && let Some(trimmed) = old.strip_suffix('\n')
            && text.ends_with(trimmed)
        {
            positions.push(text.len() - trimmed.len());
        }
        match positions.as_slice() {
            [] => {
                return Err(ExactError::NotFound {
                    index,
                    span: fresh_span(text, first_non_empty_line(&old), None),
                });
            }
            &[start] => {
                let end = (start + old.len()).min(text.len());
                if start == 0 && end == text.len() && !whole_file_read {
                    return Err(ExactError::WholeFileUnread);
                }
                spans.push((start, end, index));
            }
            many => {
                return Err(ExactError::Duplicate {
                    index,
                    count: many.len(),
                });
            }
        }
    }
    let mut ordered = spans.clone();
    ordered.sort_by_key(|(start, _, _)| *start);
    for pair in ordered.windows(2) {
        if let [prev, next] = pair
            && next.0 < prev.1
        {
            let first = prev.2.min(next.2);
            let second = prev.2.max(next.2);
            return Err(ExactError::Overlap { first, second });
        }
    }
    spans.sort_by_key(|(start, _, _)| *start);
    let mut result = text.to_owned();
    for (start, end, index) in spans.into_iter().rev() {
        if let Some(replacement) = replacements.get(index) {
            result.replace_range(start..end, &replacement.new_text);
        }
    }
    if result == text {
        return Err(ExactError::NoChange);
    }
    Ok(result)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FreshSpan {
    pub start: u64,
    pub end: u64,
    pub total: u64,
    pub body: String,
    pub anchored: bool,
}

pub(super) fn span_label(span: &FreshSpan) -> String {
    if span.anchored {
        t!(
            EDIT_SPAN_RANGE,
            start = span.start,
            end = span.end,
            total = span.total
        )
        .to_string()
    } else {
        t!(
            EDIT_SPAN_RANGE_FALLBACK,
            start = span.start,
            end = span.end,
            total = span.total
        )
        .to_string()
    }
}

pub(super) fn fresh_span(text: &str, needle: Option<&str>, line_hint: Option<usize>) -> FreshSpan {
    let all = lines(text);
    let total = all.len();
    if total == 0 {
        return FreshSpan {
            start: 1,
            end: 0,
            total: 0,
            body: String::new(),
            anchored: false,
        };
    }
    let anchor = needle
        .and_then(|needle| best_line_match(&all, needle))
        .or_else(|| line_hint.filter(|hint| *hint >= 1 && *hint <= total));
    let width = SPAN_LINE_CAP.min(total);
    let (start, end) = match anchor {
        Some(center) => {
            let center = center.min(total);
            let mut start = center.saturating_sub(width / 2).max(1);
            let end = (start + width - 1).min(total);
            start = end.saturating_sub(width - 1).max(1).min(start);
            (start, end)
        }
        None => (1, width),
    };
    let mut body = String::new();
    let mut included = 0usize;
    for line in all.iter().take(end).skip(start.saturating_sub(1)) {
        if body.len() + line.len() + 1 > SPAN_BYTE_CAP {
            break;
        }
        body.push_str(line);
        body.push('\n');
        included += 1;
    }
    let end = start + included.saturating_sub(1);
    FreshSpan {
        start: start as u64,
        end: end as u64,
        total: total as u64,
        body,
        anchored: anchor.is_some(),
    }
}

pub(super) fn first_non_empty_line(text: &str) -> Option<&str> {
    text.lines().find(|line| !line.trim().is_empty())
}

fn best_line_match(all: &[&str], needle: &str) -> Option<usize> {
    let trimmed = needle.trim();
    if trimmed.is_empty() {
        return None;
    }
    for pass in 0..3 {
        let found = all.iter().position(|line| match pass {
            0 => *line == needle,
            1 => line.trim() == trimmed,
            _ => line.contains(trimmed),
        });
        if let Some(position) = found {
            return Some(position + 1);
        }
    }
    None
}

fn normalize_target(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

fn occurrences(text: &str, target: &str) -> Vec<usize> {
    if target.is_empty() {
        return Vec::new();
    }
    let mut positions = Vec::new();
    let mut from = 0;
    while let Some(found) = text.get(from..).and_then(|rest| rest.find(target)) {
        positions.push(from + found);
        from += found + 1;
    }
    positions
}
