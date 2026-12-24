use std::fs;

use super::{
    is_ident_continue, raw_string_start, skip_char_or_lifetime, skip_quoted_string,
    skip_raw_string, workspace_rust_files,
};

fn is_quoted_string_start(bytes: &[u8], index: usize) -> Option<usize> {
    if bytes[index] == b'"' {
        return Some(index);
    }
    if (bytes[index] == b'b' || bytes[index] == b'c')
        && bytes.get(index + 1) == Some(&b'"')
        && (index == 0 || !is_ident_continue(bytes[index - 1]))
    {
        return Some(index + 1);
    }
    None
}

fn skip_block_comment(bytes: &[u8], mut index: usize, line: &mut usize) -> usize {
    let mut depth = 1usize;
    while index < bytes.len() && depth > 0 {
        if bytes[index] == b'\n' {
            *line += 1;
            index += 1;
        } else if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'*') {
            depth += 1;
            index += 2;
        } else if bytes[index] == b'*' && bytes.get(index + 1) == Some(&b'/') {
            depth -= 1;
            index += 2;
        } else {
            index += 1;
        }
    }
    index
}

fn skip_ascii_whitespace(bytes: &[u8], mut index: usize) -> usize {
    while index < bytes.len() && bytes[index].is_ascii_whitespace() {
        index += 1;
    }
    index
}

fn is_doc_eq_attr(bytes: &[u8], hash_index: usize) -> bool {
    let mut probe = hash_index + 1;
    if bytes.get(probe) == Some(&b'!') {
        probe += 1;
    }
    probe = skip_ascii_whitespace(bytes, probe);
    if bytes.get(probe) != Some(&b'[') {
        return false;
    }
    probe = skip_ascii_whitespace(bytes, probe + 1);
    if bytes.get(probe..probe + 3) != Some(b"doc")
        || bytes.get(probe + 3).copied().is_some_and(is_ident_continue)
    {
        return false;
    }
    let after_doc = skip_ascii_whitespace(bytes, probe + 3);
    bytes.get(after_doc) == Some(&b'=')
}

fn find_comment_or_doc_attr(text: &str) -> Vec<(usize, &'static str)> {
    let bytes = text.as_bytes();
    let mut violations = Vec::new();
    let mut index = 0usize;
    let mut line = 1usize;

    while index < bytes.len() {
        if bytes[index] == b'\n' {
            line += 1;
            index += 1;
            continue;
        }
        if let Some((header_len, hashes)) = raw_string_start(bytes, index) {
            let end = skip_raw_string(bytes, index + header_len, hashes);
            line += bytes[index..end].iter().filter(|&&b| b == b'\n').count();
            index = end;
            continue;
        }
        if let Some(quote) = is_quoted_string_start(bytes, index) {
            let end = skip_quoted_string(bytes, quote);
            line += bytes[index..end].iter().filter(|&&b| b == b'\n').count();
            index = end;
            continue;
        }
        if bytes[index] == b'\'' {
            let end = skip_char_or_lifetime(text, bytes, index);
            line += bytes[index..end].iter().filter(|&&b| b == b'\n').count();
            index = end;
            continue;
        }
        if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'/') {
            violations.push((line, "line comment"));
            while index < bytes.len() && bytes[index] != b'\n' {
                index += 1;
            }
            continue;
        }
        if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'*') {
            violations.push((line, "block comment"));
            index = skip_block_comment(bytes, index + 2, &mut line);
            continue;
        }
        if bytes[index] == b'#' && is_doc_eq_attr(bytes, index) {
            violations.push((line, "#[doc = ...] attribute"));
        }
        index += 1;
    }

    violations
}

#[test]
fn workspace_contains_no_rust_comments() {
    let mut all_violations = Vec::new();
    for path in workspace_rust_files() {
        let text = fs::read_to_string(&path).expect("readable Rust source file");
        for (line, kind) in find_comment_or_doc_attr(&text) {
            all_violations.push(format!("{}:{line}: {kind}", path.display()));
        }
    }
    assert!(
        all_violations.is_empty(),
        "Rust comments are forbidden across lh:\n{}",
        all_violations.join("\n")
    );
}
