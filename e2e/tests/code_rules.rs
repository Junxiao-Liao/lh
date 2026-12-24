#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[path = "code_rules/boundaries.rs"]
mod boundaries;
#[path = "code_rules/cfg_hygiene.rs"]
mod cfg_hygiene;
#[path = "code_rules/comments.rs"]
mod comments;
#[path = "code_rules/disk_safety.rs"]
mod disk_safety;
#[path = "code_rules/layering.rs"]
mod layering;
#[path = "code_rules/locales.rs"]
mod locales;
#[path = "code_rules/prompts.rs"]
mod prompts;
#[path = "code_rules/structure.rs"]
mod structure;
#[path = "code_rules/tests_layout.rs"]
mod tests_layout;

use std::fs;
use std::path::{Path, PathBuf};

pub(crate) fn workspace_root() -> PathBuf {
    let core_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    core_dir.parent().expect("workspace root").to_path_buf()
}

pub(crate) fn workspace_rust_files() -> Vec<PathBuf> {
    let root = workspace_root();
    let mut files = Vec::new();
    for member in ["lh-core", "lh-cli", "e2e"] {
        collect_rust_files(&root.join(member), &mut files);
    }
    files.sort();
    files
}

pub(crate) fn collect_rust_files(directory: &Path, files: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(directory).expect("readable directory");
    for entry in entries {
        let path = entry.expect("readable entry").path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name == "target") {
                continue;
            }
            collect_rust_files(&path, files);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
}

pub(crate) fn is_ident_continue(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

pub(crate) fn raw_string_start(bytes: &[u8], index: usize) -> Option<(usize, usize)> {
    let (prefix_len, rest_start) = if bytes[index] == b'r' {
        if index > 0 && is_ident_continue(bytes[index - 1]) {
            return None;
        }
        (1, index + 1)
    } else if (bytes[index] == b'b' || bytes[index] == b'c') && bytes.get(index + 1) == Some(&b'r')
    {
        if index > 0 && is_ident_continue(bytes[index - 1]) {
            return None;
        }
        (2, index + 2)
    } else {
        return None;
    };

    let mut pos = rest_start;
    let mut hashes = 0usize;
    while bytes.get(pos) == Some(&b'#') {
        hashes += 1;
        pos += 1;
    }
    if bytes.get(pos) == Some(&b'"') {
        Some((prefix_len + hashes + 1, hashes))
    } else {
        None
    }
}

pub(crate) fn skip_quoted_string(bytes: &[u8], mut index: usize) -> usize {
    index += 1;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => index += 2,
            b'"' => return index + 1,
            _ => index += 1,
        }
    }
    bytes.len()
}

pub(crate) fn skip_raw_string(bytes: &[u8], content_start: usize, hashes: usize) -> usize {
    let mut index = content_start;
    while index < bytes.len() {
        if bytes[index] == b'"' {
            let mut matched = 0usize;
            while matched < hashes && bytes.get(index + 1 + matched) == Some(&b'#') {
                matched += 1;
            }
            if matched == hashes {
                return index + 1 + hashes;
            }
        }
        index += 1;
    }
    bytes.len()
}

pub(crate) fn skip_char_or_lifetime(text: &str, bytes: &[u8], quote_index: usize) -> usize {
    let after = quote_index + 1;
    if after >= bytes.len() {
        return bytes.len();
    }
    if bytes[after] == b'\\' {
        let mut cursor = after + 2;
        while cursor < bytes.len() {
            if bytes[cursor] == b'\'' {
                return cursor + 1;
            }
            if bytes[cursor] == b'\\' {
                cursor += 2;
            } else {
                cursor += 1;
            }
        }
        return bytes.len();
    }
    if let Some(ch) = text[after..].chars().next() {
        let next_index = after + ch.len_utf8();
        if ch != '\'' && bytes.get(next_index) == Some(&b'\'') {
            return next_index + 1;
        }
    }
    after
}

pub(crate) fn relative_path(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

pub(crate) fn extract_string_literals(text: &str) -> Vec<(usize, String)> {
    let bytes = text.as_bytes();
    let mut literals = Vec::new();
    let mut index = 0usize;
    let mut line = 1usize;

    while index < bytes.len() {
        let Some(&byte) = bytes.get(index) else {
            break;
        };
        if byte == b'\n' {
            line += 1;
            index += 1;
            continue;
        }
        if let Some((header_len, hashes)) = raw_string_start(bytes, index) {
            let content_start = index + header_len;
            let end = skip_raw_string(bytes, content_start, hashes);
            let content_end = end.saturating_sub(hashes + 1);
            if let Some(content) = text.get(content_start..content_end) {
                literals.push((line, content.to_owned()));
            }
            if let Some(slice) = bytes.get(index..end) {
                line += slice.iter().filter(|&&b| b == b'\n').count();
            }
            index = end;
            continue;
        }
        if byte == b'"'
            || ((byte == b'b' || byte == b'c')
                && bytes.get(index + 1) == Some(&b'"')
                && (index == 0 || !bytes.get(index - 1).copied().is_some_and(is_ident_continue)))
        {
            let quote = if byte == b'"' { index } else { index + 1 };
            let end = skip_quoted_string(bytes, quote);
            let content_start = quote + 1;
            let content_end = end.saturating_sub(1);
            if let Some(content) = text.get(content_start..content_end) {
                literals.push((line, content.to_owned()));
            }
            if let Some(slice) = bytes.get(index..end) {
                line += slice.iter().filter(|&&b| b == b'\n').count();
            }
            index = end;
            continue;
        }
        if byte == b'\'' {
            let end = skip_char_or_lifetime(text, bytes, index);
            if let Some(slice) = bytes.get(index..end) {
                line += slice.iter().filter(|&&b| b == b'\n').count();
            }
            index = end;
            continue;
        }
        let Some(ch) = text.get(index..).and_then(|rest| rest.chars().next()) else {
            break;
        };
        index += ch.len_utf8();
    }

    literals
}

pub(crate) fn strip_strings(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut index = 0usize;
    while index < bytes.len() {
        if let Some((header_len, hashes)) = raw_string_start(bytes, index) {
            let end = skip_raw_string(bytes, index + header_len, hashes);
            for &b in &bytes[index..end] {
                if b == b'\n' {
                    out.push('\n');
                }
            }
            index = end;
            continue;
        }
        if bytes[index] == b'"'
            || ((bytes[index] == b'b' || bytes[index] == b'c')
                && bytes.get(index + 1) == Some(&b'"')
                && (index == 0 || !is_ident_continue(bytes[index - 1])))
        {
            let quote = if bytes[index] == b'"' {
                index
            } else {
                index + 1
            };
            let end = skip_quoted_string(bytes, quote);
            for &b in &bytes[index..end] {
                if b == b'\n' {
                    out.push('\n');
                }
            }
            index = end;
            continue;
        }
        if bytes[index] == b'\'' {
            let end = skip_char_or_lifetime(text, bytes, index);
            for &b in &bytes[index..end] {
                if b == b'\n' {
                    out.push('\n');
                }
            }
            index = end;
            continue;
        }
        let ch = text[index..].chars().next().expect("valid utf-8 char");
        out.push(ch);
        index += ch.len_utf8();
    }
    out
}
