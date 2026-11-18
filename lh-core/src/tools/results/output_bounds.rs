use super::tool_result::{Omission, ReachedLimit};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputLimits {
    pub max_lines: u64,
    pub max_bytes: u64,
}

pub const DEFAULT_OUTPUT_LIMITS: OutputLimits = OutputLimits {
    max_lines: 2000,
    max_bytes: 50 * 1024,
};

pub struct BoundedOutput {
    pub text: Option<String>,
    pub omission: Option<Omission>,
}

pub fn bound_output(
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
    let served = &window[served_from..];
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

/// Head bounding for content that reads from the start (diffs): the first
/// complete lines within both limits, with the remainder counted.
pub fn bound_head(text: &str, limits: &OutputLimits) -> BoundedOutput {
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn limits(max_lines: u64, max_bytes: u64) -> OutputLimits {
        OutputLimits {
            max_lines,
            max_bytes,
        }
    }

    fn full(text: &str) -> (Vec<u8>, bool, u64, u64) {
        let window = text.as_bytes().to_vec();
        let lines = window.iter().filter(|&&byte| byte == b'\n').count() as u64
            + u64::from(!text.is_empty() && !text.ends_with('\n'));
        (window.clone(), false, window.len() as u64, lines)
    }

    #[test]
    fn output_within_both_limits_serves_everything() {
        let (window, starts_mid_line, total_bytes, total_lines) = full("one\ntwo\nthree\n");
        let bounded = bound_output(
            &window,
            starts_mid_line,
            total_bytes,
            total_lines,
            &limits(3, 50),
        );
        assert_eq!(bounded.text.as_deref(), Some("one\ntwo\nthree\n"));
        assert_eq!(bounded.omission, None);
    }

    #[test]
    fn line_overflow_serves_the_tail_and_counts_omitted_lines() {
        let text = (1..=5)
            .map(|number| format!("line {number}\n"))
            .collect::<String>();
        let (window, starts_mid_line, total_bytes, total_lines) = full(&text);
        let bounded = bound_output(
            &window,
            starts_mid_line,
            total_bytes,
            total_lines,
            &limits(3, 500),
        );
        let omission = bounded.omission.unwrap();
        assert_eq!(bounded.text.as_deref(), Some("line 3\nline 4\nline 5\n"));
        assert_eq!(omission.reached_limit, ReachedLimit::Lines);
        assert_eq!(omission.omitted_lines, 2);
        assert_eq!(omission.omitted_bytes, 14);
        assert!(!omission.first_line_partial);
    }

    #[test]
    fn byte_overflow_with_many_lines_keeps_the_tail_within_the_byte_budget() {
        let lines: Vec<String> = (0..10).map(|_| "x".repeat(19) + "\n").collect();
        let text = lines.concat();
        let (window, starts_mid_line, total_bytes, total_lines) = full(&text);
        let bounded = bound_output(
            &window,
            starts_mid_line,
            total_bytes,
            total_lines,
            &limits(100, 60),
        );
        let omission = bounded.omission.unwrap();
        assert_eq!(omission.reached_limit, ReachedLimit::Bytes);
        assert_eq!(omission.omitted_lines, 7);
        assert_eq!(omission.omitted_bytes, 140);
        assert!(!omission.first_line_partial);
        assert_eq!(bounded.text.as_deref(), Some(&text[140..]));
    }

    #[test]
    fn a_window_cut_mid_line_serves_an_explicit_partial_first_line() {
        let text = format!("{}\ndone\n", "g".repeat(200));
        let window = text.as_bytes()[160..].to_vec();
        let bounded = bound_output(&window, true, text.len() as u64, 2, &limits(3, 60));
        let omission = bounded.omission.unwrap();
        assert_eq!(omission.reached_limit, ReachedLimit::Bytes);
        assert_eq!(omission.omitted_lines, 1);
        assert_eq!(omission.omitted_bytes, 160);
        assert!(omission.first_line_partial);
        assert_eq!(bounded.text.as_deref(), Some(&text[160..]));
    }

    #[test]
    fn a_partial_first_line_dropped_by_the_line_limit_is_not_marked() {
        let window = b"xxxx\nL1\nL2\nL3\n".to_vec();
        let bounded = bound_output(&window, true, 40, 5, &limits(2, 500));
        let omission = bounded.omission.unwrap();
        assert_eq!(omission.reached_limit, ReachedLimit::Lines);
        assert_eq!(omission.omitted_lines, 3);
        assert!(!omission.first_line_partial);
        assert_eq!(bounded.text.as_deref(), Some("L2\nL3\n"));
    }

    #[test]
    fn empty_output_serves_nothing() {
        let bounded = bound_output(&[], false, 0, 0, &DEFAULT_OUTPUT_LIMITS);
        assert_eq!(bounded.text, None);
        assert_eq!(bounded.omission, None);
    }

    #[test]
    fn head_bounding_serves_the_first_lines_and_counts_the_remainder() {
        let text: String = (0..10).map(|n| format!("line {n}\n")).collect();
        let bounded = bound_head(&text, &limits(3, 500));
        assert_eq!(bounded.text.as_deref(), Some("line 0\nline 1\nline 2\n"));
        let omission = bounded.omission.unwrap();
        assert_eq!(omission.reached_limit, ReachedLimit::Lines);
        assert_eq!(omission.omitted_lines, 7);
        let whole = bound_head("--- a\n+++ a\n", &DEFAULT_OUTPUT_LIMITS);
        assert_eq!(whole.text.as_deref(), Some("--- a\n+++ a\n"));
        assert_eq!(whole.omission, None);
    }
}
