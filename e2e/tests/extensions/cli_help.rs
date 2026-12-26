use lh_e2e::fixtures::TestFixture;

const HELP_CASES: &[(&[&str], &[&str])] = &[
    (
        &["--help"],
        &[
            "resume",
            "install",
            "list",
            "remove",
            "ext",
            "exec",
            "acp",
            "sandbox",
            "storage",
            "update",
            "uninstall",
            "--version",
            "--no-alt-screen",
            "/reload",
        ],
    ),
    (&["-h"], &["Usage:", "Options:"]),
    (
        &["help"],
        &[
            "Usage:",
            "resume",
            "install",
            "storage",
            "update",
            "uninstall",
        ],
    ),
    (&["help", "resume"], &["lh resume", "--last", "--extension"]),
    (
        &["resume", "--help"],
        &["lh resume", "--last", "choose from a list"],
    ),
    (
        &["update", "--help"],
        &["lh update", "--version", "--check", "SHA256SUMS.txt"],
    ),
    (
        &["uninstall", "-h"],
        &[
            "lh uninstall",
            "--yes",
            "--purge",
            "without a terminal it does not ask",
        ],
    ),
    (
        &["install", "--help"],
        &["lh install", "--local", "official", "Examples:"],
    ),
    (
        &["list", "-h"],
        &[
            "lh list - list installed extensions",
            "`lh ext list` is the same command",
            "[shadowed by ...]",
            "install source",
        ],
    ),
    (
        &["ext", "list", "--help"],
        &[
            "lh ext list - list installed extensions",
            "Usage:\n  lh ext list\n",
            "`lh list` is the same command",
            "[on], [off]",
            "[needs-config]",
            "official",
            "project-ro",
            "[trusted], [untrusted]",
        ],
    ),
    (&["remove", "--help"], &["lh remove", "--local", "revert"]),
    (
        &["exec", "-h"],
        &[
            "lh exec",
            "--json",
            "--jsonl",
            "--model",
            "--quiet",
            "--allow-mutations",
            "--help",
        ],
    ),
    (
        &["acp", "-h"],
        &["lh acp", "Agent Client Protocol", "--help"],
    ),
    (&["sandbox", "--help"], &["lh sandbox", "setup", "--image"]),
    (
        &["storage", "--help"],
        &[
            "lh storage",
            "status",
            "prune",
            "--all-projects",
            "--dry-run",
        ],
    ),
    (
        &["storage", "status", "--help"],
        &["lh storage status", "--all-projects"],
    ),
    (
        &["storage", "prune", "--help"],
        &[
            "lh storage prune",
            "--caches",
            "--all-projects",
            "--dry-run",
        ],
    ),
    (
        &["ext", "--help"],
        &[
            "list",
            "enable",
            "disable",
            "config",
            "mcp",
            "new",
            "copy",
            "sync",
            "diff",
            "revert",
            "verify",
            "inspect",
            "Precedence",
        ],
    ),
    (
        &["ext", "enable", "-h"],
        &["lh ext enable", "--project", "--set"],
    ),
    (&["ext", "disable", "-h"], &["lh ext disable", "--project"]),
    (
        &["ext", "config", "-h"],
        &["lh ext config", "--set", "--unset"],
    ),
    (
        &["ext", "mcp", "-h"],
        &[
            "lh ext mcp",
            "list",
            "add",
            "remove",
            "import",
            "lh ext mcp secret <name> <secret>",
            "--idle-timeout <secs>   ",
        ],
    ),
    (
        &["ext", "new", "-h"],
        &["lh ext new", "--local", "starter Lua extension"],
    ),
    (
        &["ext", "copy", "-h"],
        &["lh ext copy", "--as", "extensions-overrides"],
    ),
    (
        &["ext", "sync", "--help"],
        &["lh ext sync", "--local", "extensions-overrides"],
    ),
    (
        &["ext", "diff", "-h"],
        &["lh ext diff", "--local", "unified diff"],
    ),
    (&["ext", "revert", "--help"], &["lh ext revert", "--local"]),
    (
        &["ext", "verify", "-h"],
        &["lh ext verify", "--local", "registrations"],
    ),
    (
        &["ext", "inspect", "-h"],
        &["lh ext inspect", "--local", "extension.toml"],
    ),
];

#[test]
fn every_command_and_subcommand_has_thorough_help_without_creating_sessions() {
    let fixture = TestFixture::new("help");
    for (args, expected) in HELP_CASES {
        let out = fixture.run_lh(args);
        assert!(
            out.status.success(),
            "help for {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        for needle in *expected {
            assert!(
                stdout.contains(needle),
                "help for {:?} missing {:?}:\n{}",
                args,
                needle,
                stdout
            );
        }
    }
    assert!(!fixture.sessions_dir().exists());
    assert!(!fixture.root.join(".agents").exists());
}

#[test]
fn ext_check_is_absent_and_resume_rejects_conflicting_selectors() {
    let fixture = TestFixture::new("absent");
    let out = fixture.run_lh(&["ext", "check", "./anything"]);
    assert!(!out.status.success());
    assert_eq!(out.status.code(), Some(2));
    let conflict = fixture.run_lh(&["resume", "--last", "s-123"]);
    assert!(!conflict.status.success());
    assert_eq!(conflict.status.code(), Some(2));
}

#[test]
fn a_wrong_call_shows_the_usage_of_its_command_and_not_the_whole_help() {
    let fixture = TestFixture::new("usage-error");
    for (args, error, usage) in [
        (
            &["ext", "copy"][..],
            "lh: missing <name>\n",
            "  lh ext copy <name>",
        ),
        (
            &["exec", "--modell", "x", "hi"][..],
            "lh: unknown option --modell\n",
            "  lh exec [options]",
        ),
        (
            &["storage", "clean"][..],
            "lh: unknown command clean\n",
            "  lh storage prune",
        ),
    ] {
        let out = fixture.run_lh(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let message = String::from_utf8_lossy(&out.stderr);
        assert!(message.starts_with(error), "{message}");
        assert!(message.contains(usage), "{message}");
        assert!(
            message
                .trim_end()
                .ends_with("Add --help to see every option.")
        );
        assert!(message.lines().count() < 12, "{message}");
    }
}

#[test]
fn a_wrong_value_is_named_together_with_what_is_expected() {
    let fixture = TestFixture::new("wrong-value");
    fixture.suppress_official_extensions();
    for (args, error) in [
        (
            &["exec"][..],
            "lh: give a prompt, as an argument or piped\n",
        ),
        (
            &["exec", "--model", "m1", "hi"][..],
            "lh: m1 is not a model: write <provider>/<model>\n",
        ),
        (
            &["install", "git:example.invalid/tool"][..],
            "lh: git:example.invalid/tool is neither a directory nor a git address such as git:<host>/<owner>/<repository> or https://<host>/<repository>\n",
        ),
        (
            &["remove", "nothing"][..],
            "lh: extension nothing is not installed (global)\n",
        ),
    ] {
        let out = fixture.run_lh_with_input(args, "");
        let message = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{args:?}");
        assert!(message.ends_with(error), "{args:?}: {message}");
    }
}
