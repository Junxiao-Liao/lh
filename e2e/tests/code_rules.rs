#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    let core_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    core_dir.parent().expect("workspace root").to_path_buf()
}

fn workspace_rust_files() -> Vec<PathBuf> {
    let root = workspace_root();
    let mut files = Vec::new();
    for member in ["lh-core", "lh-cli", "e2e"] {
        collect_rust_files(&root.join(member), &mut files);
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

fn strip_strings(text: &str) -> String {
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

fn find_unit_test_attributes(text: &str) -> Vec<(usize, &'static str)> {
    let stripped = strip_strings(text);
    let mut violations = Vec::new();
    for (index, line) in stripped.lines().enumerate() {
        let compact: String = line.chars().filter(|ch| !ch.is_whitespace()).collect();
        if compact.contains("#[cfg(test)]") || compact.contains("#[cfg_attr(test,") {
            violations.push((index + 1, "cfg(test) attribute"));
        }
        if compact.contains("#[test]") || compact.contains("::test]") {
            violations.push((index + 1, "test attribute"));
        }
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
fn workspace_contains_no_unit_tests_or_non_e2e_targets() {
    let root = workspace_root();
    let mut violations = Vec::new();

    for member in ["lh-core", "lh-cli", "e2e"] {
        let mut src_files = Vec::new();
        collect_rust_files(&root.join(member).join("src"), &mut src_files);
        src_files.sort();
        for path in src_files {
            let text = fs::read_to_string(&path).expect("readable src file");
            for (line, kind) in find_unit_test_attributes(&text) {
                violations.push(format!(
                    "{}:{line}: {kind} forbidden under src/",
                    path.display()
                ));
            }
        }
    }

    for member in ["lh-core", "lh-cli"] {
        let tests_dir = root.join(member).join("tests");
        if tests_dir.exists() {
            violations.push(format!(
                "{}: test targets must live under e2e/tests",
                tests_dir.display()
            ));
        }
    }

    let e2e_tests_dir = root.join("e2e").join("tests");
    for entry in fs::read_dir(&e2e_tests_dir).expect("readable e2e/tests") {
        let path = entry.expect("readable entry").path();
        if path.is_dir() || path.extension().is_none_or(|ext| ext != "rs") {
            violations.push(format!(
                "{}: unexpected non-Rust test entry under e2e/tests",
                path.display()
            ));
            continue;
        }
        let text = fs::read_to_string(&path).expect("readable E2E test file");
        if !text.contains("#[test]") && !text.contains("#[tokio::test]") {
            violations.push(format!(
                "{}: e2e/tests file contains no test target",
                path.display()
            ));
        }
        if path.file_name().is_none_or(|name| name != "code_rules.rs")
            && !text.contains("lh_e2e::lh_bin()")
            && !text.contains("binary()")
        {
            violations.push(format!(
                "{}: E2E test target must drive the compiled lh binary",
                path.display()
            ));
        }
    }

    assert!(
        violations.is_empty(),
        "Unit tests and non-E2E test targets are forbidden across lh:\n{}",
        violations.join("\n")
    );
}

fn find_in_body_cfg_attributes(text: &str) -> Vec<usize> {
    let stripped = strip_strings(text);
    let mut violations = Vec::new();
    let mut pending_fn = false;
    let mut brace_depth = 0usize;
    let mut fn_body_depths: Vec<usize> = Vec::new();
    let mut paren_depth = 0usize;

    for (index, line) in stripped.lines().enumerate() {
        let trimmed = line.trim();
        let in_fn_body = fn_body_depths.last().is_some_and(|&d| brace_depth >= d);
        if in_fn_body {
            let compact: String = trimmed.chars().filter(|ch| !ch.is_whitespace()).collect();
            if compact.contains("#[cfg(") || compact.contains("#[cfg_attr(") {
                violations.push(index + 1);
            }
        }

        let bytes = line.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if paren_depth == 0
                && !in_fn_body
                && bytes.get(i..i + 2) == Some(b"fn")
                && (i == 0 || !is_ident_continue(bytes[i - 1]))
                && !bytes.get(i + 2).copied().is_some_and(is_ident_continue)
            {
                let rest = &line[i + 2..];
                let trimmed_rest = rest.trim_start();
                if trimmed_rest
                    .as_bytes()
                    .first()
                    .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
                {
                    pending_fn = true;
                }
                i += 2;
                continue;
            }
            match bytes[i] {
                b'(' => paren_depth += 1,
                b')' => paren_depth = paren_depth.saturating_sub(1),
                b';' if pending_fn && paren_depth == 0 => {
                    pending_fn = false;
                }
                b'{' => {
                    brace_depth += 1;
                    if pending_fn && paren_depth == 0 {
                        fn_body_depths.push(brace_depth);
                        pending_fn = false;
                    }
                }
                b'}' => {
                    if fn_body_depths.last() == Some(&brace_depth) {
                        fn_body_depths.pop();
                    }
                    brace_depth = brace_depth.saturating_sub(1);
                }
                _ => {}
            }
            i += 1;
        }
    }

    violations
}

#[test]
fn workspace_contains_no_in_body_cfg_attributes() {
    let root = workspace_root();
    let mut violations = Vec::new();
    for member in ["lh-core", "lh-cli", "e2e"] {
        let mut src_files = Vec::new();
        collect_rust_files(&root.join(member).join("src"), &mut src_files);
        src_files.sort();
        for path in src_files {
            let text = fs::read_to_string(&path).expect("readable src file");
            for line in find_in_body_cfg_attributes(&text) {
                violations.push(format!(
                    "{}:{line}: #[cfg(...)] inside function body is forbidden; hoist to whole items",
                    path.display()
                ));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "In-body #[cfg(...)] attributes are forbidden across lh:\n{}",
        violations.join("\n")
    );
}

fn crate_source_text(root: &Path, member: &str) -> String {
    let mut files = Vec::new();
    collect_rust_files(&root.join(member).join("src"), &mut files);
    files.sort();
    let mut text = String::new();
    for path in files {
        text.push_str(&fs::read_to_string(&path).expect("readable source file"));
        text.push('\n');
    }
    text
}

fn locale_keys(locale_dir: &Path) -> BTreeMap<String, String> {
    let mut keys = BTreeMap::new();
    for entry in fs::read_dir(locale_dir).expect("readable locale directory") {
        let path = entry.expect("readable entry").path();
        let name = path
            .file_name()
            .expect("file name")
            .to_string_lossy()
            .into_owned();
        if !name.ends_with(".en.toml") {
            panic!("locale file {name} must be named <domain>.en.toml");
        }
        let content = fs::read_to_string(&path).expect("readable locale file");
        let table: toml::Table = content
            .parse()
            .unwrap_or_else(|error| panic!("invalid locale {name}: {error}"));
        for (key, _) in table.into_iter().filter(|(key, _)| !key.starts_with('_')) {
            assert!(
                keys.insert(key.clone(), name.clone()).is_none(),
                "duplicate locale key {key:?} in {name}"
            );
        }
    }
    keys
}

#[test]
fn locale_keys_match_source_references() {
    let root = workspace_root();
    let mut violations = Vec::new();
    let literal = regex::Regex::new(r#"\b(?:t!\s*|tr)\(\s*"([a-z][a-z0-9_.]+)""#)
        .expect("literal locale reference pattern");
    let constant = regex::Regex::new(r#"\bconst\s+[A-Z0-9_]+\s*:\s*&str\s*=\s*"([^"]+)""#)
        .expect("locale constant pattern");
    for member in ["lh-core", "lh-cli"] {
        let crate_dir = root.join(member);
        let source = crate_source_text(&root, member);
        let keys = locale_keys(&crate_dir.join("locales/en"));
        for key in keys.keys() {
            let quoted = format!("\"{key}\"");
            if !source.contains(&quoted) {
                violations.push(format!("{member}: unused locale key {key:?}"));
            }
        }
        for capture in literal.captures_iter(&source) {
            let key = &capture[1];
            if !keys.contains_key(key) {
                violations.push(format!("{member}: missing locale key {key:?}"));
            }
        }
        let mut files = Vec::new();
        collect_rust_files(&crate_dir.join("src"), &mut files);
        for path in files {
            if !path.file_name().is_some_and(|name| name == "strings.rs") {
                continue;
            }
            let content = fs::read_to_string(&path).expect("readable strings module");
            for capture in constant.captures_iter(&content) {
                let key = &capture[1];
                if !keys.contains_key(key) {
                    violations.push(format!("{}: missing locale key {key:?}", path.display()));
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "locale key violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn tool_definition_files_cover_registered_tools() {
    let root = workspace_root();
    let tools_dir = root.join("lh-core/prompts/tools");
    let mut files = Vec::new();
    for entry in fs::read_dir(&tools_dir).expect("readable prompts/tools directory") {
        let path = entry.expect("readable entry").path();
        if path.extension().is_some_and(|ext| ext == "toml") {
            files.push(
                path.file_stem()
                    .expect("file stem")
                    .to_string_lossy()
                    .into_owned(),
            );
        }
    }
    files.sort();
    let expected: Vec<String> = [
        "ask",
        "bash",
        "deep_research",
        "dynamic_workflow",
        "edit",
        "memory",
        "plan",
        "read",
        "skill",
        "subagent",
        "write",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(files, expected, "prompts/tools coverage drifted");

    for stem in &files {
        let content = fs::read_to_string(tools_dir.join(format!("{stem}.toml"))).expect("toml");
        let parsed: toml::Value = toml::from_str(&content).expect("valid tool definition TOML");
        let table = parsed.as_table().expect("top-level table");
        let has_description = table
            .get("description")
            .and_then(toml::Value::as_str)
            .is_some_and(|text| !text.trim().is_empty());
        let mode_descriptions = table
            .get("modes")
            .and_then(toml::Value::as_table)
            .map(|modes| {
                modes.values().all(|mode| {
                    mode.as_table()
                        .and_then(|mode| mode.get("description"))
                        .and_then(toml::Value::as_str)
                        .is_some_and(|text| !text.trim().is_empty())
                })
            })
            .unwrap_or(false);
        assert!(
            has_description || mode_descriptions,
            "{stem}.toml must carry a non-empty tool or per-mode description"
        );
    }
}
