use std::fs;

use lh_e2e::{fixtures::TestFixture, mock_llm::tool_output};
use serde_json::json;

use super::{assert_rejected_without_effect, run_tool_calls_of_any_outcome};

#[cfg(unix)]
#[test]
fn a_compound_command_changes_files_only_in_the_project() {
    let fixture = TestFixture::new("compound-commands");
    let home = &fixture.home;
    let outside = [
        fixture.base.join("beside.txt"),
        home.join("in-home.txt"),
        home.join("listed.txt"),
    ];
    outside
        .iter()
        .for_each(|file| fs::write(file, "keep").unwrap());
    std::os::unix::fs::symlink(home, fixture.root.join("link-to-home")).unwrap();
    let refused = [
        "rm -f ../beside.txt; true".to_owned(),
        "true && rm -f ~/in-home.txt".to_owned(),
        "true && rm -f \"$HOME/in-home.txt\"".to_owned(),
        "true; rm -f link-to-home/listed.txt".to_owned(),
        format!("echo gone >{}; true", outside[0].display()),
        format!("rm -f {}/*.txt", home.display()),
    ];
    let accepted = [
        "printf made > made.txt 2>/dev/null; true",
        "cat > script.js <<'END'\n// uses ../beside.txt\nimport \"../beside.txt\"\nEND\ntrue",
        "printf '/api/users ok' | grep -c '/api/users' > count.txt",
    ];
    let commands = refused
        .iter()
        .map(String::as_str)
        .chain(accepted)
        .enumerate()
        .map(|(index, command)| (format!("call{index}"), command))
        .collect::<Vec<_>>();
    let run = run_tool_calls_of_any_outcome(
        &fixture,
        commands
            .iter()
            .map(|(id, command)| (id.as_str(), "bash", json!({ "command": command })))
            .collect(),
    );
    commands
        .iter()
        .take(refused.len())
        .for_each(|(id, _)| assert_rejected_without_effect(&fixture, &run, id));
    for file in &outside {
        assert_eq!(fs::read_to_string(file).unwrap(), "keep", "{file:?}");
    }
    for (file, content) in [
        ("made.txt", "made"),
        (
            "script.js",
            "// uses ../beside.txt\nimport \"../beside.txt\"\n",
        ),
        ("count.txt", "1\n"),
    ] {
        assert_eq!(
            fs::read_to_string(fixture.root.join(file)).unwrap(),
            content,
            "{file}"
        );
    }
}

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
