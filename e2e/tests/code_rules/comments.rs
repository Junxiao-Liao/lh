use std::fs;

use super::{
    is_ident_continue, raw_string_start, skip_char_or_lifetime, skip_quoted_string,
    skip_raw_string, workspace_rust_files,
};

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
            let mut depth = 1usize;
            index += 2;
            while index < bytes.len() && depth > 0 {
                if bytes[index] == b'\n' {
                    line += 1;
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
            continue;
        }
        if bytes[index] == b'#' {
            let mut probe = index + 1;
            if bytes.get(probe) == Some(&b'!') {
                probe += 1;
            }
            while probe < bytes.len() && bytes[probe].is_ascii_whitespace() {
                probe += 1;
            }
            if bytes.get(probe) == Some(&b'[') {
                probe += 1;
                while probe < bytes.len() && bytes[probe].is_ascii_whitespace() {
                    probe += 1;
                }
                if bytes.get(probe..probe + 3) == Some(b"doc")
                    && !bytes.get(probe + 3).copied().is_some_and(is_ident_continue)
                {
                    let mut after_doc = probe + 3;
                    while after_doc < bytes.len() && bytes[after_doc].is_ascii_whitespace() {
                        after_doc += 1;
                    }
                    if bytes.get(after_doc) == Some(&b'=') {
                        violations.push((line, "#[doc = ...] attribute"));
                    }
                }
            }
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
