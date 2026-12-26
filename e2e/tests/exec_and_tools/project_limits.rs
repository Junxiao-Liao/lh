use std::fs;

use lh_e2e::{fixtures::TestFixture, mock_llm::tool_output};
use serde_json::json;

use super::{assert_rejected_without_effect, run_tool_calls_of_any_outcome};

#[test]
fn a_tilde_in_the_path_of_a_file_tool_means_the_home_directory() {
    let fixture = TestFixture::new("tilde-path");
    fs::write(fixture.home.join("notes.txt"), "from home\n").unwrap();
    let run = run_tool_calls_of_any_outcome(
        &fixture,
        vec![
            ("read", "read", json!({ "path": "~/notes.txt" })),
            (
                "write",
                "write",
                json!({ "path": "~/new.txt", "content": "x\n" }),
            ),
        ],
    );
    let output = tool_output(&run.server, "read");
    assert!(output.contains("from home"), "{output}");
    assert_rejected_without_effect(&fixture, &run, "write");
    assert!(!fixture.root.join("~").exists());
}
