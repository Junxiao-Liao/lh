#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

struct CliFixture {
    base: PathBuf,
    root: PathBuf,
    home: PathBuf,
}

impl CliFixture {
    fn new(tag: &str) -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!(
            "lh-ext-cli-{tag}-{}-{time}-{serial}",
            std::process::id()
        ));
        let root = base.join("project");
        let home = base.join("home");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&home).unwrap();
        fs::write(root.join("AGENTS.md"), "# test\n").unwrap();
        Self { base, root, home }
    }

    fn run_lh(&self, args: &[&str]) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_lh"))
            .args(args)
            .current_dir(&self.root)
            .env("HOME", &self.home)
            .output()
            .unwrap()
    }
}

impl Drop for CliFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn write_local_extension(dir: &Path, name: &str, version: &str, body: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(
        dir.join("extension.toml"),
        format!(
            "name = \"{name}\"\nversion = \"{version}\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n"
        ),
    )
    .unwrap();
    fs::write(dir.join("main.lua"), body).unwrap();
}

fn init_git_extension(dir: &Path, name: &str, version: &str) -> String {
    write_local_extension(
        dir,
        name,
        version,
        "error('must never execute during install')\n",
    );
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    git(&["init"]);
    git(&["config", "user.email", "test@example.com"]);
    git(&["config", "user.name", "Test"]);
    git(&["add", "."]);
    git(&["commit", "-m", "initial"]);
    git(&["tag", "v1"]);
    git(&["rev-parse", "HEAD"])
}

#[test]
fn every_command_and_subcommand_has_thorough_help_without_creating_sessions() {
    let fixture = CliFixture::new("help");
    let cases: &[(&[&str], &[&str])] = &[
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
            &["Usage:", "resume", "install", "update", "uninstall"],
        ),
        (&["help", "resume"], &["lh resume", "--last", "--extension"]),
        (
            &["resume", "--help"],
            &["lh resume", "--last", "session picker"],
        ),
        (
            &["update", "--help"],
            &["lh update", "--version", "--check", "SHA256SUMS.txt"],
        ),
        (
            &["uninstall", "-h"],
            &["lh uninstall", "--yes", "preserves", "sandbox"],
        ),
        (
            &["install", "--help"],
            &["lh install", "--local", "official", "Examples:"],
        ),
        (
            &["list", "-h"],
            &["lh list", "shadowed", "recorded install source"],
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
        (
            &["ext", "--help"],
            &[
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
    for (args, expected) in cases {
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
    assert!(!fixture.root.join(".agents/sessions").exists());
}

#[test]
fn ext_new_scaffolds_user_and_project_extensions() {
    let fixture = CliFixture::new("new");
    let user = fixture.run_lh(&["ext", "new", "my_tool"]);
    assert!(
        user.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&user.stderr)
    );
    let user_manifest = fixture
        .home
        .join(".local/share/lh/extensions/my_tool/extension.toml");
    assert!(user_manifest.is_file());
    let text = fs::read_to_string(user_manifest).unwrap();
    assert!(text.contains("name = \"my_tool\""));
    assert!(text.contains("kinds = [\"tool\"]"));
    assert!(
        fixture
            .home
            .join(".local/share/lh/extensions/my_tool/main.lua")
            .is_file()
    );

    let project = fixture.run_lh(&["ext", "new", "project_tool", "--local"]);
    assert!(
        project.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&project.stderr)
    );
    assert!(
        fixture
            .root
            .join(".agents/extensions/project_tool/extension.toml")
            .is_file()
    );
    assert!(
        fixture
            .root
            .join(".agents/extensions/project_tool/main.lua")
            .is_file()
    );
}

#[test]
fn ext_verify_and_inspect_report_extension_details() {
    let fixture = CliFixture::new("verify");
    let sample = fixture.root.join("verify-ext");
    write_local_extension(
        &sample,
        "verify-ext",
        "0.2.0",
        "register_tool(\"verify-ext\", \"demo\", {}, function() return \"ok\" end)\n",
    );

    let verify_path = fixture.run_lh(&["ext", "verify", "./verify-ext"]);
    assert!(
        verify_path.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&verify_path.stderr)
    );
    let verified = String::from_utf8_lossy(&verify_path.stdout);
    assert!(verified.contains("verified verify-ext 0.2.0"));
    assert!(verified.contains("verify-ext"));

    let install = fixture.run_lh(&["install", "./verify-ext"]);
    assert!(
        install.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&install.stderr)
    );

    let verify_name = fixture.run_lh(&["ext", "verify", "verify-ext"]);
    assert!(
        verify_name.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&verify_name.stderr)
    );

    let inspect = fixture.run_lh(&["ext", "inspect", "verify-ext"]);
    assert!(
        inspect.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&inspect.stderr)
    );
    let inspected = String::from_utf8_lossy(&inspect.stdout);
    assert!(inspected.contains("verify-ext 0.2.0"));
    assert!(inspected.contains("scope: user"));
    assert!(inspected.contains("extension.toml"));
    assert!(inspected.contains("main.lua"));
    assert!(inspected.contains("source:"));

    let missing = fixture.run_lh(&["ext", "inspect", "missing-ext"]);
    assert!(!missing.status.success());
    assert!(
        String::from_utf8_lossy(&missing.stderr).contains("not installed"),
        "stderr: {}",
        String::from_utf8_lossy(&missing.stderr)
    );

    let broken = fixture.root.join("broken-ext");
    write_local_extension(&broken, "broken-ext", "0.1.0", "error('broken'\n");
    let bad_verify = fixture.run_lh(&["ext", "verify", "./broken-ext"]);
    assert!(!bad_verify.status.success());
}

#[test]
fn install_list_remove_local_and_project_work_without_sessions() {
    let fixture = CliFixture::new("local");
    let sample = fixture.root.join("sample-ext");
    write_local_extension(
        &sample,
        "sample-ext",
        "0.1.0",
        "register_tool(\"sample-ext\", \"demo\", {}, function() return \"ok\" end)\n",
    );

    let install = fixture.run_lh(&["install", "./sample-ext"]);
    assert!(
        install.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&install.stderr)
    );
    assert!(
        fixture
            .home
            .join(".local/share/lh/extensions/sample-ext/main.lua")
            .is_file()
    );
    assert!(!fixture.root.join(".agents/sessions").exists());

    let list = fixture.run_lh(&["list"]);
    assert!(list.status.success());
    let listed = String::from_utf8_lossy(&list.stdout);
    assert!(listed.contains("User extensions:"));
    assert!(listed.contains("sample-ext 0.1.0"));
    assert!(listed.contains("source:"));

    let install_local = fixture.run_lh(&["install", "./sample-ext", "-l"]);
    assert!(
        install_local.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&install_local.stderr)
    );
    assert!(
        fixture
            .root
            .join(".agents/extensions/sample-ext/main.lua")
            .is_file()
    );

    let list_both = fixture.run_lh(&["list"]);
    assert!(list_both.status.success());
    let listed_both = String::from_utf8_lossy(&list_both.stdout);
    assert!(listed_both.contains("Project extensions:"));
    assert!(listed_both.contains("[untrusted]"));
    assert!(listed_both.contains("[shadowed by project]"));

    let remove_user = fixture.run_lh(&["remove", "sample-ext"]);
    assert!(remove_user.status.success());
    let remove_project = fixture.run_lh(&["remove", "sample-ext", "--local"]);
    assert!(remove_project.status.success());

    let empty = fixture.run_lh(&["list"]);
    assert!(empty.status.success());
    assert!(String::from_utf8_lossy(&empty.stdout).contains("no extensions installed"));
}

#[test]
fn git_install_copy_sync_diff_revert_and_fork_work_end_to_end() {
    let fixture = CliFixture::new("git-dynamic_workflow");
    let repo = fixture.base.join("git-ext");
    let sha = init_git_extension(&repo, "git-tool", "1.4.0");
    let repo_url = repo.to_string_lossy().replace('\\', "/");
    let prefix = if repo_url.starts_with('/') {
        "git:file://"
    } else {
        "git:file:///"
    };
    let spec = format!("{prefix}{repo_url}");

    let install = fixture.run_lh(&["install", &spec]);
    assert!(
        install.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&install.stderr)
    );
    let stdout = String::from_utf8_lossy(&install.stdout);
    assert!(stdout.contains("git-tool"));
    assert!(stdout.contains(&sha[..12]));

    let copy = fixture.run_lh(&["ext", "copy", "git-tool"]);
    assert!(
        copy.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&copy.stderr)
    );
    let override_lua = fixture
        .home
        .join(".local/share/lh/extensions-overrides/git-tool/main.lua");
    assert!(override_lua.is_file());
    fs::write(
        &override_lua,
        "register_tool(\"git-tool\", \"edited\", {}, function() return \"edited\" end)\n",
    )
    .unwrap();

    write_local_extension(
        &repo,
        "git-tool",
        "1.5.0",
        "register_tool(\"git-tool\", \"v15\", {}, function() return \"v15\" end)\n",
    );
    for args in [&["add", "."][..], &["commit", "-m", "v1.5.0"][..]] {
        let out = Command::new("git")
            .current_dir(&repo)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success());
    }

    let sync = fixture.run_lh(&["ext", "sync", "git-tool"]);
    assert!(
        sync.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&sync.stderr)
    );
    let sync_out = String::from_utf8_lossy(&sync.stdout);
    assert!(sync_out.contains("updated"));
    assert!(sync_out.contains("local override kept"));

    let diff = fixture.run_lh(&["ext", "diff", "git-tool"]);
    assert!(diff.status.success());
    let diff_out = String::from_utf8_lossy(&diff.stdout);
    assert!(diff_out.contains("--- upstream/main.lua"));
    assert!(diff_out.contains("+++ override/main.lua"));

    let fork = fixture.run_lh(&["ext", "copy", "git-tool", "--as", "git-tool-fork"]);
    assert!(
        fork.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&fork.stderr)
    );
    assert!(
        fixture
            .home
            .join(".local/share/lh/extensions/git-tool-fork/extension.toml")
            .is_file()
    );

    let revert = fixture.run_lh(&["ext", "revert", "git-tool"]);
    assert!(revert.status.success());
    assert!(!override_lua.exists());

    let remove = fixture.run_lh(&["remove", &spec]);
    assert!(remove.status.success());
}

#[test]
fn ext_check_is_absent_and_resume_rejects_conflicting_selectors() {
    let fixture = CliFixture::new("absent");
    let out = fixture.run_lh(&["ext", "check", "./anything"]);
    assert!(!out.status.success());
    assert_eq!(out.status.code(), Some(2));
    let conflict = fixture.run_lh(&["resume", "--last", "s-123"]);
    assert!(!conflict.status.success());
    assert_eq!(conflict.status.code(), Some(2));
}

#[test]
fn install_official_extensions_and_non_tty_tui_guard() {
    let fixture = CliFixture::new("official");

    let non_tty = fixture.run_lh(&[]);
    assert_eq!(non_tty.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&non_tty.stderr);
    assert!(
        stderr.contains("lh exec"),
        "non-tty guard should suggest lh exec: {stderr}"
    );

    let install_all = fixture.run_lh(&["install", "official"]);
    assert!(
        install_all.status.success(),
        "install official failed: {}",
        String::from_utf8_lossy(&install_all.stderr)
    );
    let listed = fixture.run_lh(&["list"]);
    assert!(listed.status.success());
    let listed_out = String::from_utf8_lossy(&listed.stdout);
    for name in [
        "openrouter",
        "openai",
        "anthropic",
        "gemini",
        "web_fetch",
        "web_search",
    ] {
        assert!(
            listed_out.contains(name),
            "expected official extension {name} in:\n{listed_out}"
        );
        assert!(
            fixture
                .home
                .join(format!(".local/share/lh/extensions/{name}/extension.toml"))
                .is_file()
        );
    }

    let remove_one = fixture.run_lh(&["remove", "web_search"]);
    assert!(remove_one.status.success());
    assert!(
        !fixture
            .home
            .join(".local/share/lh/extensions/web_search/extension.toml")
            .exists()
    );

    let install_one = fixture.run_lh(&["install", "official:web_search"]);
    assert!(
        install_one.status.success(),
        "install official:web_search failed: {}",
        String::from_utf8_lossy(&install_one.stderr)
    );
    assert!(
        fixture
            .home
            .join(".local/share/lh/extensions/web_search/extension.toml")
            .is_file()
    );
}

#[test]
fn toml_only_provider_extensions_install_for_user_and_validate_entry_requirement() {
    let fixture = CliFixture::new("toml-only");

    let toml_src = fixture.root.join("toml-only");
    fs::create_dir_all(&toml_src).unwrap();
    fs::write(
        toml_src.join("extension.toml"),
        concat!(
            "name = \"toml-only\"\n",
            "version = \"0.2.0\"\n",
            "description = \"Declarative provider extension\"\n",
            "primitives = []\n",
            "kinds = []\n",
            "\n",
            "[provider]\n",
            "id = \"toml-only\"\n",
            "base_url = \"https://example.invalid/v1\"\n",
            "format = \"responses\"\n",
            "\n",
            "[provider.auth]\n",
            "kind = \"none\"\n",
        ),
    )
    .unwrap();

    let install_user = fixture.run_lh(&["install", "./toml-only"]);
    assert!(
        install_user.status.success(),
        "install toml-only user failed: {}",
        String::from_utf8_lossy(&install_user.stderr)
    );
    let installed_user_dir = fixture.home.join(".local/share/lh/extensions/toml-only");
    assert!(installed_user_dir.join("extension.toml").is_file());
    assert!(!installed_user_dir.join("main.lua").exists());

    let install_project = fixture.run_lh(&["install", "./toml-only", "-l"]);
    assert!(!install_project.status.success());
    let project_stderr = String::from_utf8_lossy(&install_project.stderr);
    assert!(
        project_stderr.contains("project extension toml-only may not declare a provider"),
        "unexpected project install stderr: {project_stderr}"
    );
    assert!(!fixture.root.join(".agents/extensions/toml-only").exists());

    let listed = fixture.run_lh(&["list"]);
    assert!(listed.status.success());
    let listed_out = String::from_utf8_lossy(&listed.stdout);
    assert!(
        listed_out.contains("toml-only 0.2.0"),
        "list output:\n{listed_out}"
    );

    let install_official = fixture.run_lh(&["install", "official"]);
    assert!(
        install_official.status.success(),
        "install official failed: {}",
        String::from_utf8_lossy(&install_official.stderr)
    );
    let ext_root = fixture.home.join(".local/share/lh/extensions");
    for name in ["anthropic", "openai", "openrouter"] {
        assert!(
            ext_root.join(name).join("extension.toml").is_file(),
            "{name} missing extension.toml"
        );
        assert!(
            !ext_root.join(name).join("main.lua").exists(),
            "{name} should not have main.lua"
        );
    }
    for name in ["gemini", "web_fetch", "web_search"] {
        assert!(
            ext_root.join(name).join("extension.toml").is_file(),
            "{name} missing extension.toml"
        );
        assert!(
            ext_root.join(name).join("main.lua").is_file(),
            "{name} should have main.lua"
        );
    }

    let invalid_src = fixture.root.join("invalid-tool");
    fs::create_dir_all(&invalid_src).unwrap();
    fs::write(
        invalid_src.join("extension.toml"),
        "name = \"invalid-tool\"\nversion = \"0.1.0\"\nkinds = [\"tool\"]\n",
    )
    .unwrap();
    let invalid_install = fixture.run_lh(&["install", "./invalid-tool"]);
    assert!(!invalid_install.status.success());
    let stderr = String::from_utf8_lossy(&invalid_install.stderr);
    assert!(
        stderr.contains("must set entry when declaring kinds"),
        "unexpected stderr: {stderr}"
    );
}
