use sha2::{Digest, Sha256};
use url::Url;

use crate::project_state::research_passage_recorded_path;

use super::types::PassageId;

const MAX_PASSAGE_CHARS: usize = 2_400;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedPassage {
    pub passage_id: PassageId,
    pub excerpt_span: String,
    pub text: String,
    pub byte_len: u64,
    pub file_rel_path: String,
}

pub fn canonicalize_url(raw: &str) -> String {
    let trimmed = raw.trim();
    let Ok(mut parsed) = Url::parse(trimmed) else {
        return trimmed.to_owned();
    };
    let scheme = parsed.scheme().to_ascii_lowercase();
    let _ = parsed.set_scheme(&scheme);
    if let Some(host) = parsed.host_str() {
        let lower = host.to_ascii_lowercase();
        let stripped = lower.strip_prefix("www.").unwrap_or(&lower);
        let _ = parsed.set_host(Some(stripped));
    }
    let default_port = matches!(
        (scheme.as_str(), parsed.port()),
        ("http", Some(80)) | ("https", Some(443))
    );
    if default_port {
        let _ = parsed.set_port(None);
    }
    parsed.set_fragment(None);
    let mut query_pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(key, _)| !is_tracking_param(key))
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    query_pairs.sort();
    if query_pairs.is_empty() {
        parsed.set_query(None);
    } else {
        let mut serializer = parsed.query_pairs_mut();
        serializer.clear();
        for (key, value) in &query_pairs {
            serializer.append_pair(key, value);
        }
    }
    let path = parsed.path().to_owned();
    if path.len() > 1 && path.ends_with('/') {
        parsed.set_path(path.trim_end_matches('/'));
    }
    parsed.into()
}

pub fn canonicalize_workspace_locator(path: &str, revision: Option<&str>) -> String {
    let normalized = path.trim().replace('\\', "/");
    let trimmed = normalized.trim_start_matches("./");
    match revision {
        Some(rev) if !rev.is_empty() => format!("file://{trimmed}@{rev}"),
        _ => format!("file://{trimmed}"),
    }
}

pub fn normalize_for_match(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

pub fn derive_passage_id(canonical_locator: &str, text: &str) -> PassageId {
    let normalized = normalize_for_match(text);
    let mut hasher = Sha256::new();
    hasher.update(canonical_locator.as_bytes());
    hasher.update(b"\n");
    hasher.update(normalized.as_bytes());
    let digest = hasher.finalize();
    let hex = format!(
        "p-{:02x}{:02x}{:02x}{:02x}",
        digest[0], digest[1], digest[2], digest[3]
    );
    match PassageId::new(hex) {
        Ok(id) => id,
        Err(_) => unreachable!(),
    }
}

pub fn plan_passages(
    run_id: &str,
    canonical_locator: &str,
    text: &str,
    line_start: Option<u64>,
) -> Vec<PlannedPassage> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let chunks = chunk_text(trimmed, MAX_PASSAGE_CHARS, line_start);
    let mut seen = std::collections::HashSet::new();
    let mut planned = Vec::new();
    for (span, chunk) in chunks {
        let passage_id = derive_passage_id(canonical_locator, &chunk);
        if !seen.insert(passage_id.clone()) {
            continue;
        }
        let file_rel_path = research_passage_recorded_path(run_id, passage_id.as_str());
        let byte_len = chunk.len() as u64;
        planned.push(PlannedPassage {
            passage_id,
            excerpt_span: span,
            text: chunk,
            byte_len,
            file_rel_path,
        });
    }
    planned
}

fn chunk_text(text: &str, max_chars: usize, line_start: Option<u64>) -> Vec<(String, String)> {
    if text.chars().count() <= max_chars {
        let span = match line_start {
            Some(first) => {
                let count = text.lines().count().max(1) as u64;
                format!("lines:{first}..{}", first + count - 1)
            }
            None => format!("bytes:0..{}", text.len()),
        };
        return vec![(span, text.to_owned())];
    }
    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut current_chars = 0usize;
    let mut start_byte = 0usize;
    let mut cursor_byte = 0usize;
    let mut current_start_line = line_start.unwrap_or(1);
    let mut current_line = current_start_line;
    for segment in text.split_inclusive('\n') {
        let seg_chars = segment.chars().count();
        if current_chars > 0 && current_chars + seg_chars > max_chars {
            let trimmed = current.trim().to_owned();
            if !trimmed.is_empty() {
                let span = match line_start {
                    Some(_) => format!("lines:{current_start_line}..{}", current_line.saturating_sub(1).max(current_start_line)),
                    None => format!("bytes:{start_byte}..{cursor_byte}"),
                };
                chunks.push((span, trimmed));
            }
            current.clear();
            current_chars = 0;
            start_byte = cursor_byte;
            current_start_line = current_line;
        }
        if seg_chars > max_chars {
            let mut slice_start = 0usize;
            for (offset, _) in segment.char_indices() {
                if segment[slice_start..offset].chars().count() >= max_chars {
                    let piece = segment[slice_start..offset].trim().to_owned();
                    if !piece.is_empty() {
                        let span = match line_start {
                            Some(_) => format!("lines:{current_line}..{current_line}"),
                            None => format!(
                                "bytes:{}..{}",
                                cursor_byte + slice_start,
                                cursor_byte + offset
                            ),
                        };
                        chunks.push((span, piece));
                    }
                    slice_start = offset;
                }
            }
            let tail = segment[slice_start..].trim().to_owned();
            if !tail.is_empty() {
                let span = match line_start {
                    Some(_) => format!("lines:{current_line}..{current_line}"),
                    None => format!(
                        "bytes:{}..{}",
                        cursor_byte + slice_start,
                        cursor_byte + segment.len()
                    ),
                };
                chunks.push((span, tail));
            }
            cursor_byte += segment.len();
            start_byte = cursor_byte;
            current_line += 1;
            current_start_line = current_line;
            continue;
        }
        current.push_str(segment);
        current_chars += seg_chars;
        cursor_byte += segment.len();
        current_line += 1;
    }
    let trimmed = current.trim().to_owned();
    if !trimmed.is_empty() {
        let span = match line_start {
            Some(_) => format!(
                "lines:{current_start_line}..{}",
                current_line.saturating_sub(1).max(current_start_line)
            ),
            None => format!("bytes:{start_byte}..{cursor_byte}"),
        };
        chunks.push((span, trimmed));
    }
    chunks
}

fn is_tracking_param(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower.starts_with("utm_")
        || matches!(
            lower.as_str(),
            "fbclid" | "gclid" | "mc_cid" | "mc_eid" | "ref" | "ref_src"
        )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn canonicalize_url_normalizes_host_tracking_and_fragment() {
        assert_eq!(
            canonicalize_url("HTTPS://WWW.Example.COM:443/docs/a/?utm_source=x&b=2&a=1#top"),
            "https://example.com/docs/a?a=1&b=2"
        );
    }

    #[test]
    fn passage_ids_are_content_addressed_and_deduplicated() {
        let a = derive_passage_id("https://example.com/a", "Hello   world");
        let b = derive_passage_id("https://example.com/a", "hello world");
        let c = derive_passage_id("https://example.com/a", "different excerpt");
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(a.as_str().starts_with("p-"));
    }
}
