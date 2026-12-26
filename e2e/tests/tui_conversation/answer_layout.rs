use std::{fmt::Write as _, path::Path};

use lh_e2e::mock_llm::MockLlmServer;
use lh_e2e::pty::{line_containing, wait_for};

use super::{fixture_with, open, text, wait_for_end_of_turn};

const ANSWER: &str = "\
| Crate | Files | Note |
|:------|------:|:----:|
| core | 7 | a \\| b |
| command line | 1234 | x |

```rust
fn main() {}
```

ANSWER_END";

fn end_of(line: &str, needle: &str) -> usize {
    let start = line.find(needle).unwrap_or_else(|| panic!("{line}"));
    line[..start + needle.len()].chars().count()
}

#[test]
fn an_answer_keeps_the_shape_the_model_gave_it() {
    let server = MockLlmServer::start_texts(vec![text(ANSWER)]);
    let fixture = fixture_with("answer-layout", &server);
    let mut pty = open(&fixture, 90, 40);
    pty.write("show a table\r").unwrap();
    let screen = wait_for_end_of_turn(&mut pty, "ANSWER_END");

    let row = |needle: &str| line_containing(&screen, needle).unwrap();
    let files = end_of(row("Files"), "Files");
    assert_eq!(end_of(row("│ core"), " 7"), files, "{screen}");
    assert_eq!(end_of(row("command line"), "1234"), files, "{screen}");
    assert!(row("│ core").contains("a | b"), "{screen}");

    let top = row("─ rust ").trim_end();
    let code = row("fn main() {}").trim_end();
    assert!(top.ends_with('╮') && code.ends_with('╎'), "{screen}");
    assert_eq!(top.chars().count(), code.chars().count(), "{screen}");

    let lines = screen.lines().collect::<Vec<_>>();
    let prompt = lines
        .iter()
        .rposition(|line| line.contains("show a table"))
        .unwrap();
    let rules_above = lines[..prompt]
        .iter()
        .filter(|line| line.trim().chars().all(|c| c == '─') && !line.trim().is_empty())
        .count();
    assert_eq!(rules_above, 1, "{screen}");
}

#[test]
fn code_without_an_end_still_stands_in_a_closed_box() {
    let server = MockLlmServer::start_texts(vec![text("```rust\nfn unfinished() {")]);
    let fixture = fixture_with("open-code", &server);
    let mut pty = open(&fixture, 60, 24);
    pty.write("write code\r").unwrap();
    let screen = wait_for_end_of_turn(&mut pty, "fn unfinished() {");
    let below = screen
        .lines()
        .skip_while(|line| !line.contains("fn unfinished() {"))
        .nth(1)
        .unwrap()
        .trim_end();
    assert!(below.starts_with('╰') && below.ends_with('╯'), "{screen}");
}

#[test]
fn the_lines_below_are_counted_once() {
    let mut answer = String::new();
    for line in 0..60 {
        writeln!(answer, "- line {line}").unwrap();
    }
    answer.push_str("\nANSWER_END");
    let server = MockLlmServer::start_texts(vec![text(&answer)]);
    let fixture = fixture_with("lines-below", &server);
    let mut pty = open(&fixture, 90, 24);
    pty.write("count\r").unwrap();
    wait_for_end_of_turn(&mut pty, "ANSWER_END");
    pty.write("\x1b[5~").unwrap();
    let screen = wait_for(&mut pty, "Jump to bottom");
    assert!(!screen.contains("↑ "), "{screen}");
}

#[test]
fn the_path_of_an_export_is_readable_in_a_narrow_terminal() {
    let server = MockLlmServer::start_texts(vec![text("ANSWER_END")]);
    let fixture = fixture_with("export-path", &server);
    let mut pty = open(&fixture, 50, 24);
    pty.write("hello\r").unwrap();
    wait_for_end_of_turn(&mut pty, "ANSWER_END");
    pty.write("/export\r").unwrap();
    let screen = wait_for(&mut pty, ".md");
    let shown = screen.split_whitespace().collect::<String>();
    let exports = fixture.exports_dir();
    let from_home = exports.strip_prefix(&fixture.home).unwrap();
    let expected = Path::new("~")
        .join(from_home)
        .display()
        .to_string()
        .replace(' ', "");
    assert!(shown.contains(&expected), "{screen}");
    let file = std::fs::read_dir(&exports)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .next()
        .unwrap();
    assert!(shown.contains(&file), "{screen}");
}
