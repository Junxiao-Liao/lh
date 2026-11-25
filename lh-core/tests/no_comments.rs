#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};

fn workspace_rust_files() -> Vec<PathBuf> {
    let core_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = core_dir.parent().expect("workspace root");
    let mut files = Vec::new();
    for member in ["lh-core", "lh-cli"] {
        collect_rust_files(&workspace_root.join(member), &mut files);
    }
    files.sort();
    files
}

fn collect_rust_files(directory: &Path, files: &mut Vec<PathBuf>) {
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

fn is_ident_continue(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn raw_string_start(bytes: &[u8], index: usize) -> Option<(usize, usize)> {
    let (prefix_len, rest_start) = if bytes[index] == b'r' {
        if index > 0 && is_ident_continue(bytes[index - 1]) {
            return None;
        }
        (1, index + 1)
    } else if (bytes[index] == b'b' || bytes[index] == b'c')
        && bytes.get(index + 1) == Some(&b'r')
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

fn skip_quoted_string(bytes: &[u8], mut index: usize) -> usize {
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

fn skip_raw_string(bytes: &[u8], content_start: usize, hashes: usize) -> usize {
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

fn skip_char_or_lifetime(text: &str, bytes: &[u8], quote_index: usize) -> usize {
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
            let quote = if bytes[index] == b'"' { index } else { index + 1 };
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

#[test]
fn scanner_ignores_strings_and_detects_comments() {
    let clean = r####"
        #[doc(hidden)]
        pub mod testing {}
        const URL: &str = "https://example.com/a//b";
        const GLOB: &str = "src/**";
        const RAW: &str = r#"// not a comment /* neither */"#;
        const CHAR: char = '/';
        pub fn f<'a>(x: &'a str) -> &'a str { x }
    "####;
    assert!(find_comment_or_doc_attr(clean).is_empty());

    assert_eq!(find_comment_or_doc_attr("fn a() {} // hi\n"), vec![(1, "line comment")]);
    assert_eq!(find_comment_or_doc_attr("/// doc\nfn a() {}\n"), vec![(1, "line comment")]);
    assert_eq!(find_comment_or_doc_attr("//! mod\n"), vec![(1, "line comment")]);
    assert_eq!(
        find_comment_or_doc_attr("/* outer /* inner */ outer */\n"),
        vec![(1, "block comment")]
    );
    assert_eq!(
        find_comment_or_doc_attr("#[doc = \"hi\"]\nfn a() {}\n"),
        vec![(1, "#[doc = ...] attribute")]
    );
}
