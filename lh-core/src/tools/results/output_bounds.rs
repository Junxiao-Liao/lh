use super::tool_result::{Omission, ReachedLimit};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputLimits {
    pub max_lines: u64,
    pub max_bytes: u64,
}

pub(crate) const DEFAULT_OUTPUT_LIMITS: OutputLimits = OutputLimits {
    max_lines: 2000,
    max_bytes: 50 * 1024,
};

pub(crate) struct BoundedOutput {
    pub text: Option<String>,
    pub omission: Option<Omission>,
}

pub(crate) fn bound_output(
    window: &[u8],
    window_starts_mid_line: bool,
    total_bytes: u64,
    total_lines: u64,
    limits: &OutputLimits,
) -> BoundedOutput {
    if total_bytes <= limits.max_bytes && total_lines <= limits.max_lines {
        return BoundedOutput {
            text: text_of(window),
            omission: None,
        };
    }
    let segments = line_segments(window);
    let mut served_from = window.len();
    let mut served_bytes = 0;
    let mut served_full_lines = 0;
    let mut first_line_partial = false;
    let mut reached_limit = if total_lines > limits.max_lines {
        ReachedLimit::Lines
    } else {
        ReachedLimit::Bytes
    };
    for (index, segment) in segments.iter().enumerate().rev() {
        let is_partial = index == 0 && window_starts_mid_line;
        if served_bytes + segment.len() as u64 > limits.max_bytes {
            reached_limit = ReachedLimit::Bytes;
            break;
        }
        if !is_partial && served_full_lines == limits.max_lines {
            reached_limit = ReachedLimit::Lines;
            break;
        }
        served_from = segment.start;
        served_bytes += segment.len() as u64;
        if is_partial {
            first_line_partial = true;
        } else {
            served_full_lines += 1;
        }
    }
    let served = window.get(served_from..).unwrap_or_default();
    BoundedOutput {
        text: text_of(served),
        omission: Some(Omission {
            reached_limit,
            omitted_lines: total_lines - served_full_lines,
            omitted_bytes: total_bytes - served_bytes,
            first_line_partial,
        }),
    }
}

fn text_of(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(bytes).into_owned();
    (!text.is_empty()).then_some(text)
}

pub(crate) fn bound_head(text: &str, limits: &OutputLimits) -> BoundedOutput {
    let total_bytes = text.len() as u64;
    let total_lines = text.lines().count() as u64;
    if total_bytes <= limits.max_bytes && total_lines <= limits.max_lines {
        return BoundedOutput {
            text: (!text.is_empty()).then(|| text.to_owned()),
            omission: None,
        };
    }
    let mut served = String::new();
    let mut served_lines = 0u64;
    let mut reached_limit = ReachedLimit::Lines;
    for line in text.split_inclusive('\n') {
        if served_lines >= limits.max_lines {
            reached_limit = ReachedLimit::Lines;
            break;
        }
        if served.len() as u64 + line.len() as u64 > limits.max_bytes {
            reached_limit = ReachedLimit::Bytes;
            if line.len() as u64 > limits.max_bytes {
                let room = limits.max_bytes as usize - served.len();
                served.extend(line.get(..line.floor_char_boundary(room)));
                served_lines += 1;
            }
            break;
        }
        served.push_str(line);
        served_lines += 1;
    }
    let omission = Some(Omission {
        reached_limit,
        omitted_lines: total_lines - served_lines,
        omitted_bytes: total_bytes - served.len() as u64,
        first_line_partial: false,
    });
    BoundedOutput {
        text: (!served.is_empty()).then_some(served),
        omission,
    }
}

fn line_segments(window: &[u8]) -> Vec<std::ops::Range<usize>> {
    let mut segments = Vec::new();
    let mut start = 0;
    for (index, &byte) in window.iter().enumerate() {
        if byte == b'\n' {
            segments.push(start..index + 1);
            start = index + 1;
        }
    }
    if start < window.len() {
        segments.push(start..window.len());
    }
    segments
}

pub(crate) fn json_text(value: &serde_json::Value) -> String {
    let line = value.to_string();
    if line.len() as u64 <= DEFAULT_OUTPUT_LIMITS.max_bytes {
        return line;
    }
    serde_json::to_string_pretty(value).unwrap_or(line)
}
