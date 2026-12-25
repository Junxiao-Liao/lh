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
    wait_for(&mut pty, "› config");
    pty.write("\x1b[Z").unwrap();
    let page = wait_for(&mut pty, "Kept per project");
    for (label, value) in [
        ("Sessions", "100"),
        ("Deep research runs", "20"),
        ("Unused for", "90 days"),
        ("Total size", "512 MB"),
        ("File size", "1 MB"),
        ("Older files kept", "4"),
    ] {
        assert!(
            line_containing(&page, label).is_some_and(|line| line.contains(value)),
            "{label}: {page}"
        );
    }
    pty.write("\r0\r").unwrap();
    wait_for(&mut pty, "not saved: enter a whole number of at least 1");
    pty.write("\x1b").unwrap();
    let page = wait_for_screen(
        &mut pty,
        |s| !s.contains("not saved"),
        "the closed number editor",
    );
    assert!(
        line_containing(&page, "Sessions").is_some_and(|line| line.contains("100")),
        "one Esc closes the editor and stays on the page: {page}"
    );
    pty.write("\r2\r").unwrap();
    wait_for_screen(
        &mut pty,
        |s| {
            line_containing(s, "Sessions")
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
        |s| line_containing(s, "Sessions").is_some_and(|line| line.contains("100")),
        "an empty value restores the default",
    );

    pty.write("\x1b[B\x1b[B\x1b[B\r").unwrap();
    wait_for(&mut pty, "enter save");
    pty.write("lots\r").unwrap();
    wait_for(&mut pty, "not saved: enter a size such as 512 MB");
    pty.write("\x7f\x7f\x7f\x7f2 mb\r").unwrap();
    wait_for_screen(
        &mut pty,
        |s| line_containing(s, "Total size").is_some_and(|line| line.contains("2 MB")),
        "a size in megabytes",
    );
    assert_eq!(
        fixture.project_config_value("storage.max_project_bytes"),
        Some("2097152".to_owned())
    );
}
