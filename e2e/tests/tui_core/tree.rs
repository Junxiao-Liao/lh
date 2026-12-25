use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::MockChatServer;
use lh_e2e::pty::{line_containing, status_line, wait_for, wait_for_screen};

use super::wait_for_exported_transcript;

#[test]
fn tree_rewind_shrinks_rendered_transcript_measures_ctx_and_exports_active_branch() {
    let fixture = TestFixture::new("tree-rewind-shrink");
    let server = MockChatServer::start(vec!["ALPHA_REPLY", "BETA_REPLY"]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_tui(100, 30);
    wait_for(&mut pty, "Quick Start");

    pty.write("FIRST_PROMPT\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| {
            screen.contains("ALPHA_REPLY")
                && status_line(screen).contains("ctx")
                && !status_line(screen).contains("running")
        },
        "first turn reply and ctx indicator",
    );
    pty.write("SECOND_PROMPT\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("BETA_REPLY") && !status_line(screen).contains("running"),
        "second turn reply",
    );

    pty.write("/tree\r").unwrap();
    wait_for_screen(
        &mut pty,
        |s| s.contains("Conversation Tree") && s.contains("BETA_REPLY"),
        "tree overlay",
    );
    pty.write("\x1b[A\x1b[A").unwrap();
    wait_for_screen(
        &mut pty,
        |s| line_containing(s, "ALPHA_REPLY").is_some_and(|l| l.contains('▶')),
        "select ALPHA_REPLY",
    );
    pty.write("\r").unwrap();

    let rewound = wait_for_screen(
        &mut pty,
        |s| {
            !s.contains("Conversation Tree")
                && s.contains("conversation rewound")
                && s.contains("ALPHA_REPLY")
                && !s.contains("BETA_REPLY")
                && !s.contains("SECOND_PROMPT")
        },
        "rewound transcript",
    );
    assert!(
        rewound.contains("FIRST_PROMPT") && !status_line(&rewound).contains("cache"),
        "{rewound}"
    );
    wait_for_screen(
        &mut pty,
        |screen| status_line(screen).contains("ctx"),
        "the context share of the shorter conversation",
    );

    pty.write("/export\r").unwrap();
    let exported = wait_for_exported_transcript(&mut pty, &fixture.exports_dir());
    let markdown = std::fs::read_to_string(exported).unwrap();
    assert!(markdown.contains("FIRST_PROMPT") && markdown.contains("ALPHA_REPLY"));
    assert!(!markdown.contains("SECOND_PROMPT") && !markdown.contains("BETA_REPLY"));

    pty.write("/tree\r").unwrap();
    wait_for_screen(
        &mut pty,
        |s| s.contains("Conversation Tree") && s.contains("FIRST_PROMPT"),
        "reopen tree",
    );
    pty.write("\x1b[A").unwrap();
    wait_for_screen(
        &mut pty,
        |s| line_containing(s, "FIRST_PROMPT").is_some_and(|l| l.contains('▶')),
        "select FIRST_PROMPT",
    );
    pty.write("\r").unwrap();
    let at_start = wait_for_screen(
        &mut pty,
        |s| {
            !s.contains("Conversation Tree")
                && s.contains("rewound to the start of the conversation")
                && !s.contains("ALPHA_REPLY")
        },
        "rewound to start",
    );
    assert!(!at_start.contains("Quick Start") && at_start.contains("FIRST_PROMPT"));
    assert!(!status_line(&at_start).contains("ctx"), "{at_start}");
}
