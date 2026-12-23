use std::fs;

use super::{collect_rust_files, is_ident_continue, strip_strings, workspace_root};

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
