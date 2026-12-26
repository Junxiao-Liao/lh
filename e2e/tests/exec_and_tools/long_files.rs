use std::fs;

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::tool_output;
use serde_json::json;
use sha2::{Digest, Sha256};

use super::{exact_edit, run_tool_calls};

fn numbered_lines(count: usize) -> String {
    (1..=count).map(|line| format!("line {line}\n")).collect()
}

fn hashline_tag(content: &[u8]) -> String {
    Sha256::digest(content)
        .iter()
        .take(2)
        .map(|byte| format!("{byte:02X}"))
        .collect()
}

#[test]
fn a_long_file_can_be_replaced_once_every_line_was_read() {
    let fixture = TestFixture::new("long-file-replace");
    let path = fixture.root.join("long.txt");
    fs::write(&path, numbered_lines(2500)).unwrap();
    let replace = || json!({ "path": "long.txt", "content": "short\n" });
    let run = run_tool_calls(
        &fixture,
        vec![
            ("start", "read", json!({ "path": "long.txt" })),
            ("too-early", "write", replace()),
            (
                "rest",
                "read",
                json!({ "path": "long.txt", "offset": 2001 }),
            ),
            ("replace", "write", replace()),
        ],
    );
    let start = tool_output(&run.server, "start");
    assert!(
        start.contains("[Served lines 1-2000 of 2500. Use offset 2001 to continue.]"),
        "{start}"
    );
    let refused = tool_output(&run.server, "too-early");
    assert!(refused.contains("was not read in full"), "{refused}");
    let replaced = tool_output(&run.server, "replace");
    assert!(replaced.contains("changes applied"), "{replaced}");
    assert_eq!(fs::read_to_string(&path).unwrap(), "short\n");
}

#[test]
fn a_part_of_a_very_large_file_can_be_read_and_edited() {
    let fixture = TestFixture::new("very-large-file");
    let path = fixture.root.join("large.log");
    let filler = "x".repeat(1000);
    let content = (1..=17_000)
        .map(|line| format!("{line} {filler}\n"))
        .collect::<String>();
    assert!(content.len() > 16 * 1024 * 1024);
    fs::write(&path, content).unwrap();
    fs::File::create(fixture.root.join("too-large.log"))
        .unwrap()
        .set_len((1 << 30) + 1)
        .unwrap();
    let run = run_tool_calls(
        &fixture,
        vec![
            (
                "part",
                "read",
                json!({ "path": "large.log", "offset": 16_500, "limit": 2 }),
            ),
            (
                "change",
                "edit",
                exact_edit("large.log", "\n16501 x", "\nchanged x"),
            ),
            ("too-large", "read", json!({ "path": "too-large.log" })),
        ],
    );
    let part = tool_output(&run.server, "part");
    assert!(part.contains("\n16500 x"), "{part}");
    assert!(part.contains("Served lines 16500-16501 of 17000"), "{part}");
    let changed = tool_output(&run.server, "change");
    assert!(changed.contains("+changed x"), "{changed}");
    assert!(fs::read_to_string(&path).unwrap().contains("\nchanged x"));
    let refused = tool_output(&run.server, "too-large");
    assert!(refused.contains("use bash to inspect it"), "{refused}");
}

#[test]
fn the_beginning_of_a_very_long_line_says_how_much_is_missing() {
    let fixture = TestFixture::new("very-long-line");
    let long_line = format!("{}end-of-line", "{\"a\":1},".repeat(10_000));
    fs::write(
        fixture.root.join("data.json"),
        format!("{long_line}\nsecond line\n"),
    )
    .unwrap();
    let run = run_tool_calls(
        &fixture,
        vec![
            ("long", "read", json!({ "path": "data.json" })),
            ("next", "read", json!({ "path": "data.json", "offset": 2 })),
        ],
    );
    let long = tool_output(&run.server, "long");
    assert!(!long.contains("end-of-line"), "{long}");
    let missing = long_line.len() - 50 * 1024;
    assert!(
        long.contains(&format!(
            "Only the beginning of line 1 is shown; {missing} more bytes of it can be read with bash"
        )) && long.contains("Use offset 2 to continue."),
        "{long}"
    );
    assert!(tool_output(&run.server, "next").contains("second line"));
}

#[test]
fn text_in_another_encoding_can_be_read_but_not_written_back() {
    let fixture = TestFixture::new("other-encodings");
    let write = |name: &str, bytes: &[u8]| fs::write(fixture.root.join(name), bytes).unwrap();
    let latin = b"caf\xe9 au lait\nplain\n";
    write("latin.txt", latin);
    let utf16 = [0xFEFF]
        .into_iter()
        .chain("first \u{1F600}\r\nsecond\r\n".encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<u8>>();
    write("windows.txt", &utf16);
    write("records.bin", b"text\0more");
    write("cars.txt", b"BMW and others\n");
    let run = run_tool_calls(
        &fixture,
        vec![
            ("latin", "read", json!({ "path": "latin.txt" })),
            ("change", "edit", exact_edit("latin.txt", "plain", "new")),
            ("utf16", "read", json!({ "path": "windows.txt" })),
            ("binary", "read", json!({ "path": "records.bin" })),
            ("cars", "read", json!({ "path": "cars.txt" })),
        ],
    );
    let shown = tool_output(&run.server, "latin");
    assert!(
        shown.contains("caf\u{FFFD} au lait\nplain") && shown.contains("Not UTF-8: 1 bytes"),
        "{shown}"
    );
    let refused = tool_output(&run.server, "change");
    assert!(refused.contains("is binary or not UTF-8"), "{refused}");
    assert_eq!(fs::read(fixture.root.join("latin.txt")).unwrap(), latin);
    let shown = tool_output(&run.server, "utf16");
    assert!(
        shown.contains("first \u{1F600}\nsecond") && shown.contains("UTF-16"),
        "{shown}"
    );
    let record = tool_output(&run.server, "binary");
    assert!(!record.contains("more"), "{record}");
    assert!(tool_output(&run.server, "cars").contains("BMW and others"));
}

#[test]
fn hashline_edits_reach_long_lines_and_every_part_that_was_read() {
    let fixture = TestFixture::new("hashline-long-lines");
    fixture.configure_key("edit.mode", "hashline");
    let long_line = format!("{}end-of-line", "word ".repeat(200));
    let content = format!("{long_line}\n{}", numbered_lines(2500));
    fs::write(fixture.root.join("long.txt"), &content).unwrap();
    let tag = hashline_tag(content.as_bytes());
    let patch = |operations: &str| json!({ "input": format!("*** Begin Patch\n[long.txt#{tag}]\n{operations}\n*** End Patch\n") });
    let run = run_tool_calls(
        &fixture,
        vec![
            ("start", "read", json!({ "path": "long.txt" })),
            (
                "rest",
                "read",
                json!({ "path": "long.txt", "offset": 2001 }),
            ),
            ("too-far", "edit", patch("CUT 1.=200000")),
            (
                "change",
                "edit",
                patch("PUT 1:\n+short\nCUT 2.=3\nPUT 2501:\n+last"),
            ),
        ],
    );
    let start = tool_output(&run.server, "start");
    assert!(start.contains("end-of-line\n2:line 1"), "{start}");
    let refused = tool_output(&run.server, "too-far");
    assert!(
        refused.contains("invalid line range 1-200000 in long.txt, which has 2501 lines"),
        "{refused}"
    );
    let changed = fs::read_to_string(fixture.root.join("long.txt")).unwrap();
    assert!(
        changed.starts_with("short\nline 3\n") && changed.ends_with("line 2499\nlast\n"),
        "{}",
        tool_output(&run.server, "change")
    );
}
