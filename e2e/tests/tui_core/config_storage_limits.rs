use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::MockLlmServer;
use lh_e2e::pty::{line_containing, wait_for, wait_for_screen};

#[test]
fn a_storage_limit_set_in_config_is_used_by_the_cleanup() {
    let fixture = TestFixture::new("config-storage-limits");
    let server = MockLlmServer::start_texts(Vec::new());
    fixture.configured_mock_server(&server.base_url());
    for prompt in ["FIRST_SESSION", "SECOND_SESSION", "THIRD_SESSION"] {
        fixture.run_exec(&[prompt]);
    }
    assert_eq!(fixture.session_ids().len(), 3);

    let mut pty = fixture.spawn_tui(80, 24);
    wait_for(&mut pty, "Quick Start");
    pty.write("/config\r").unwrap();
    wait_for(&mut pty, "Model + effort cascade");
    pty.write("\x1b[Z").unwrap();
    let page = wait_for(&mut pty, "Storage Limits");
    for (label, value) in [
        ("Sessions to keep", "100"),
        ("Research runs to keep", "20"),
        ("Keep for days", "90"),
        ("Project size in bytes", "536870912 (512.0 MB)"),
    ] {
        assert!(
            line_containing(&page, label).is_some_and(|line| line.contains(value)),
            "{label}: {page}"
        );
    }
    pty.write("\r\x7f\x7f\x7f0\r").unwrap();
    wait_for(&mut pty, "Not saved: enter a whole number of at least 1");
    pty.write("\x1b").unwrap();
    let page = wait_for_screen(
        &mut pty,
        |s| !s.contains("Not saved"),
        "the closed number editor",
    );
    assert!(
        line_containing(&page, "Sessions to keep").is_some_and(|line| line.contains("100")),
        "one Esc closes the editor and stays on the page: {page}"
    );
    pty.write("\r\x7f\x7f\x7f2\r").unwrap();
    wait_for_screen(
        &mut pty,
        |s| {
            line_containing(s, "Sessions to keep")
                .is_some_and(|line| line.contains('2') && line.contains("project"))
        },
        "the new limit",
    );
    assert_eq!(
        fixture.project_config_value("storage.max_sessions_per_project"),
        Some("2".to_owned())
    );

    let pruned = fixture.run_lh(&["storage", "prune"]);
    assert!(pruned.status.success());
    assert_eq!(fixture.session_ids().len(), 2);

    pty.write("\r\x7f\r").unwrap();
    wait_for_screen(
        &mut pty,
        |s| line_containing(s, "Sessions to keep").is_some_and(|line| line.contains("100")),
        "an empty value restores the default",
    );
}
