//! Pure secret-pattern scrubbing and bounded single-line diagnostic text
//! formatting. Diagnostics never emit raw credential values.

const REDACTED: &str = "[REDACTED]";
const PREFIXED_KEYS: &[&str] = &[
    "sk-ant-", "sk-", "pk-", "ghp_", "gho_", "AKIA", "AIza", "xoxb-", "xoxp-", "xoxa-", "xoxr-",
    "xoxs-",
];
const SECRET_KEYS: &[&str] = &[
    "authorization",
    "access_token",
    "refresh_token",
    "auth_token",
    "client_secret",
    "private_key",
    "session_key",
    "api_key",
    "api-key",
    "apikey",
    "password",
    "passwd",
    "secret",
    "token",
    "key",
];

pub fn scrub_secrets(input: &str) -> String {
    let pass_one = scrub_auth_headers_and_tokens(input);
    scrub_key_value_assignments(&pass_one)
}

pub fn bound_diagnostic(input: &str, max_chars: usize) -> String {
    let scrubbed = scrub_secrets(input);
    let normalized: String = scrubbed
        .chars()
        .map(|character| if character.is_control() { ' ' } else { character })
        .collect();
    let trimmed = normalized.trim();
    if max_chars == 0 {
        return String::new();
    }
    let total = trimmed.chars().count();
    if total <= max_chars {
        return trimmed.to_owned();
    }
    let keep = max_chars.saturating_sub(3);
    let prefix: String = trimmed.chars().take(keep).collect();
    format!("{prefix}...")
}

fn scrub_auth_headers_and_tokens(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut index = 0;
    while index < input.len() {
        let rest = &input[index..];
        if let Some((prefix_len, end)) = match_auth_scheme(rest) {
            output.push_str(&rest[..prefix_len]);
            output.push_str(REDACTED);
            index += end;
            continue;
        }
        if is_token_boundary(input, index)
            && let Some(end) = match_prefixed_token(rest)
        {
            output.push_str(REDACTED);
            index += end;
            continue;
        }
        let Some(character) = rest.chars().next() else {
            break;
        };
        output.push(character);
        index += character.len_utf8();
    }
    output
}

fn scrub_key_value_assignments(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut index = 0;
    while index < input.len() {
        let rest = &input[index..];
        if is_key_boundary(input, index)
            && let Some((keep_end, value_end)) = match_key_value(rest)
        {
            output.push_str(&rest[..keep_end]);
            output.push_str(REDACTED);
            index += value_end;
            continue;
        }
        let Some(character) = rest.chars().next() else {
            break;
        };
        output.push(character);
        index += character.len_utf8();
    }
    output
}

fn match_auth_scheme(rest: &str) -> Option<(usize, usize)> {
    let scheme = ["bearer", "basic"]
        .into_iter()
        .find(|candidate| starts_with_ascii_ignore_case(rest, candidate))?;
    let after_scheme = &rest[scheme.len()..];
    let ws_len = after_scheme
        .bytes()
        .take_while(|byte| *byte == b' ' || *byte == b'\t')
        .count();
    if ws_len == 0 {
        return None;
    }
    let token = &after_scheme[ws_len..];
    let token_len = token
        .bytes()
        .take_while(|byte| is_token_byte(*byte))
        .count();
    if token_len < 8 {
        return None;
    }
    Some((scheme.len() + ws_len, scheme.len() + ws_len + token_len))
}

fn match_prefixed_token(rest: &str) -> Option<usize> {
    let prefix = PREFIXED_KEYS
        .iter()
        .find(|candidate| rest.starts_with(*candidate))?;
    let tail = &rest[prefix.len()..];
    let tail_len = tail
        .bytes()
        .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_' || *byte == b'-')
        .count();
    if tail_len < 8 {
        return None;
    }
    Some(prefix.len() + tail_len)
}

fn match_key_value(rest: &str) -> Option<(usize, usize)> {
    let key = SECRET_KEYS
        .iter()
        .find(|candidate| starts_with_ascii_ignore_case(rest, candidate))?;
    let mut cursor = key.len();
    // Require exact key token end (allow closing quote around JSON keys).
    if rest[cursor..]
        .bytes()
        .next()
        .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    {
        return None;
    }
    if rest[cursor..].starts_with('"') || rest[cursor..].starts_with('\'') {
        cursor += 1;
    }
    let after_key = &rest[cursor..];
    let ws_before = after_key
        .bytes()
        .take_while(|byte| *byte == b' ' || *byte == b'\t')
        .count();
    let sep_offset = cursor + ws_before;
    let sep = rest[sep_offset..].bytes().next()?;
    if sep != b'=' && sep != b':' {
        return None;
    }
    // Only match bare `key=` in query strings (`?key=` / `&key=`) to avoid false
    // positives on diagnostic messages like `key: debug_log.max_bytes`.
    if *key == "key" && sep != b'=' {
        return None;
    }
    let mut value_start = sep_offset + 1;
    value_start += rest[value_start..]
        .bytes()
        .take_while(|byte| *byte == b' ' || *byte == b'\t')
        .count();
    let quote = match rest[value_start..].bytes().next() {
        Some(b'"') => {
            value_start += 1;
            Some(b'"')
        }
        Some(b'\'') => {
            value_start += 1;
            Some(b'\'')
        }
        _ => None,
    };
    let value_tail = &rest[value_start..];
    let value_len = match quote {
        Some(q) => value_tail
            .bytes()
            .take_while(|byte| *byte != q && *byte != b'\n' && *byte != b'\r')
            .count(),
        None => value_tail
            .bytes()
            .take_while(|byte| {
                !byte.is_ascii_whitespace()
                    && *byte != b'&'
                    && *byte != b';'
                    && *byte != b','
                    && *byte != b'"'
                    && *byte != b'\''
            })
            .count(),
    };
    if value_len == 0 || value_tail[..value_len].starts_with(REDACTED) {
        return None;
    }
    if (starts_with_ascii_ignore_case(value_tail, "bearer")
        || starts_with_ascii_ignore_case(value_tail, "basic"))
        && let Some(scheme_len) = ["bearer", "basic"]
            .into_iter()
            .find(|scheme| starts_with_ascii_ignore_case(value_tail, scheme))
            .map(str::len)
        && value_tail[scheme_len..]
            .bytes()
            .next()
            .is_some_and(|byte| byte == b' ' || byte == b'\t')
        && value_tail[scheme_len..].trim_start().starts_with(REDACTED)
    {
        return None;
    }
    Some((value_start, value_start + value_len))
}

fn is_token_boundary(full: &str, index: usize) -> bool {
    let Some(prev) = full[..index].bytes().next_back() else {
        return true;
    };
    !(prev.is_ascii_alphanumeric() || prev == b'_' || prev == b'-')
}

fn is_key_boundary(full: &str, index: usize) -> bool {
    let Some(prev) = full[..index].bytes().next_back() else {
        return true;
    };
    !(prev.is_ascii_alphanumeric() || prev == b'_')
}

fn is_token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(byte, b'.' | b'_' | b'~' | b'+' | b'/' | b'-' | b'=')
}

fn starts_with_ascii_ignore_case(haystack: &str, needle: &str) -> bool {
    haystack
        .get(..needle.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(needle))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn scrubs_bearer_and_prefixed_api_keys() {
        assert_eq!(
            scrub_secrets("Authorization: Bearer abcdefgh12345678=="),
            "Authorization: Bearer [REDACTED]"
        );
        assert_eq!(
            scrub_secrets("failed with sk-1234567890abcdef and ghp_abcdefghij123456"),
            "failed with [REDACTED] and [REDACTED]"
        );
    }

    #[test]
    fn scrubs_key_value_and_query_secrets_without_breaking_non_secrets() {
        assert_eq!(
            scrub_secrets("https://example.test/v1?key=secretvalue123&model=gpt"),
            "https://example.test/v1?key=[REDACTED]&model=gpt"
        );
        assert_eq!(
            scrub_secrets(r#"{"api_key": "top-secret-value", "model": "m1"}"#),
            r#"{"api_key": "[REDACTED]", "model": "m1"}"#
        );
        assert_eq!(
            scrub_secrets("Bearer of good news; key: debug_log.max_bytes"),
            "Bearer of good news; key: debug_log.max_bytes"
        );
    }

    #[test]
    fn bound_diagnostic_normalizes_newlines_and_truncates() {
        assert_eq!(
            bound_diagnostic("line1\nline2\twith token=verysecret123", 64),
            "line1 line2 with token=[REDACTED]"
        );
        assert_eq!(bound_diagnostic("abcdefghij", 7), "abcd...");
    }
}
