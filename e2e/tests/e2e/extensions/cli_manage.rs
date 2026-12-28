use lh_e2e::failure_details::ShownCommand;
use std::{fs, path::Path, process::Command};

use lh_e2e::fixtures::{OFFICIAL_EXTENSION_NAMES, OPT_IN_OFFICIAL, TestFixture};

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
            .shown_output()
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
fn ext_new_scaffolds_user_and_project_extensions() {
    let fixture = TestFixture::new("new");
    let user = fixture.run_lh(&["ext", "new", "my_tool"]);
    assert!(
        user.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&user.stderr)
    );
    let user_manifest = fixture
        .roots()
        .global_extensions_dir()
        .join("my_tool/extension.toml");
    assert!(user_manifest.is_file());
    let text = fs::read_to_string(user_manifest).unwrap();
    assert!(text.contains("name = \"my_tool\""));
    assert!(text.contains("kinds = [\"tool\"]"));
    assert!(
        fixture
            .roots()
            .global_extensions_dir()
            .join("my_tool/main.lua")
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
            .project_paths()
            .extensions_directory()
            .join("project_tool/extension.toml")
            .is_file()
    );
    assert!(
        fixture
            .project_paths()
            .extensions_directory()
            .join("project_tool/main.lua")
            .is_file()
    );
    assert!(!fixture.root.join(".agents").exists());
}

#[test]
fn ext_verify_and_inspect_report_extension_details() {
    let fixture = TestFixture::new("verify");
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
    assert!(inspected.contains("scope: global"));
    assert!(inspected.contains("extension.toml"));
    assert!(inspected.contains("main.lua"));
    assert!(inspected.contains("source:"));

    let missing = fixture.run_lh(&["ext", "inspect", "missing-ext"]);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("not installed"));

    let broken = fixture.root.join("broken-ext");
    write_local_extension(&broken, "broken-ext", "0.1.0", "error('broken'\n");
    let bad_verify = fixture.run_lh(&["ext", "verify", "./broken-ext"]);
    assert!(!bad_verify.status.success());
}

#[test]
fn install_list_remove_local_and_project_work_without_sessions() {
    let fixture = TestFixture::new("local");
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
            .roots()
            .global_extensions_dir()
            .join("sample-ext/main.lua")
            .is_file()
    );
    assert!(!fixture.sessions_dir().exists());
    assert!(!fixture.root.join(".agents").exists());

    let list = fixture.run_lh(&["list"]);
    assert!(list.status.success());
    let listed = String::from_utf8_lossy(&list.stdout);
    assert!(listed.contains("Global extensions:"));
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
            .project_paths()
            .extensions_directory()
            .join("sample-ext/main.lua")
            .is_file()
    );
    assert!(!fixture.root.join(".agents").exists());

    let list_both = fixture.run_lh(&["list"]);
    assert!(list_both.status.success());
    let listed_both = String::from_utf8_lossy(&list_both.stdout);
    assert!(listed_both.contains("Project extensions:"));
    assert!(listed_both.contains("[untrusted]"));
    assert!(listed_both.contains("[shadowed by project]"));

    assert!(fixture.run_lh(&["remove", "sample-ext"]).status.success());
    assert!(
        fixture
            .run_lh(&["remove", "sample-ext", "--local"])
            .status
            .success()
    );

    let empty = fixture.run_lh(&["list"]);
    assert!(empty.status.success());
    assert!(String::from_utf8_lossy(&empty.stdout).contains("no extensions installed"));
}

#[test]
fn git_install_copy_sync_diff_revert_and_fork_work_end_to_end() {
    let fixture = TestFixture::new("git-dynamic-workflow");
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
    assert!(stdout.contains("git-tool") && stdout.contains(&sha[..12]));

    let copy = fixture.run_lh(&["ext", "copy", "git-tool"]);
    assert!(
        copy.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&copy.stderr)
    );
    let override_lua = fixture
        .roots()
        .global_extensions_overrides_dir()
        .join("git-tool/main.lua");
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
            .shown_output()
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
    assert!(
        sync_out.contains("updated") && sync_out.contains("your copy is used and did not change")
    );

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
            .roots()
            .global_extensions_dir()
            .join("git-tool-fork/extension.toml")
            .is_file()
    );

    assert!(
        fixture
            .run_lh(&["ext", "revert", "git-tool"])
            .status
            .success()
    );
    assert!(!override_lua.exists());
    assert!(fixture.run_lh(&["remove", &spec]).status.success());
}

#[test]
fn install_official_extensions_and_non_tty_tui_guard() {
    let fixture = TestFixture::new("official");
    let non_tty = fixture.run_lh(&[]);
    assert_eq!(non_tty.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&non_tty.stderr).contains("lh exec"));

    let install_all = fixture.run_lh(&["install", "official"]);
    assert!(
        install_all.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&install_all.stderr)
    );
    let listed = fixture.run_lh(&["list"]);
    assert!(listed.status.success());
    let listed_out = String::from_utf8_lossy(&listed.stdout);
    let ext_root = fixture.roots().global_extensions_dir();
    for name in OFFICIAL_EXTENSION_NAMES {
        assert!(
            listed_out.contains(name),
            "expected {name} in:\n{listed_out}"
        );
        assert!(
            ext_root.join(name).join("extension.toml").is_file(),
            "missing {name}"
        );
    }
    assert!(fixture.run_lh(&["remove", "web_search"]).status.success());
    assert!(!ext_root.join("web_search/extension.toml").exists());
    assert!(
        fixture
            .run_lh(&["install", "official:web_search"])
            .status
            .success()
    );
    assert!(ext_root.join("web_search/extension.toml").is_file());
}

#[test]
fn toml_only_provider_extensions_install_for_user_and_validate_entry_requirement() {
    let fixture = TestFixture::new("toml-only");
    let toml_src = fixture.root.join("toml-only");
    fs::create_dir_all(&toml_src).unwrap();
    fs::write(
        toml_src.join("extension.toml"),
        concat!(
            "name = \"toml-only\"\nversion = \"0.2.0\"\ndescription = \"Declarative provider\"\n",
            "primitives = []\nkinds = []\n\n[provider]\nid = \"toml-only\"\n",
            "base_url = \"https://example.invalid/v1\"\nformat = \"responses\"\n\n",
            "[provider.auth]\nkind = \"none\"\n",
        ),
    )
    .unwrap();
    assert!(fixture.run_lh(&["install", "./toml-only"]).status.success());
    let installed_user_dir = fixture.roots().global_extensions_dir().join("toml-only");
    assert!(installed_user_dir.join("extension.toml").is_file());
    assert!(!installed_user_dir.join("main.lua").exists());

    let install_project = fixture.run_lh(&["install", "./toml-only", "-l"]);
    assert!(!install_project.status.success());
    assert!(
        String::from_utf8_lossy(&install_project.stderr)
            .contains("project extension toml-only may not declare a provider")
    );
    assert!(
        !fixture
            .project_paths()
            .extensions_directory()
            .join("toml-only")
            .exists()
    );

    assert!(fixture.run_lh(&["install", "official"]).status.success());
    let ext_root = fixture.roots().global_extensions_dir();
    for name in ["anthropic", "openai", "openrouter"] {
        assert!(ext_root.join(name).join("extension.toml").is_file());
        assert!(!ext_root.join(name).join("main.lua").exists());
    }
    for name in ["gemini", "mcp", "web_fetch", "web_search"]
        .into_iter()
        .chain(OPT_IN_OFFICIAL.iter().copied())
    {
        assert!(
            ext_root.join(name).join("extension.toml").is_file(),
            "missing {name} manifest"
        );
        assert!(
            ext_root.join(name).join("main.lua").is_file(),
            "missing {name} main.lua"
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
    assert!(
        String::from_utf8_lossy(&invalid_install.stderr)
            .contains("must set entry when declaring kinds")
    );
}

#[test]
fn only_project_extensions_in_the_agents_directory_are_listed_as_read_only() {
    let fixture = TestFixture::new("source-labels");
    let body = "register_tool(\"demo\", \"demo\", {}, function() return \"ok\" end)\n";
    write_local_extension(&fixture.root.join("both-ext"), "both-ext", "0.1.0", body);
    write_local_extension(
        &fixture.root.join(".agents/extensions/agents-ext"),
        "agents-ext",
        "0.1.0",
        body,
    );
    for arguments in [
        &["install", "./both-ext"][..],
        &["install", "./both-ext", "--local"][..],
        &["install", "official:web_fetch"][..],
    ] {
        assert!(
            fixture.run_lh(arguments).status.success(),
            "{arguments:?} failed"
        );
    }

    let listed = fixture.run_lh(&["ext", "list"]);
    let listed = String::from_utf8(listed.stdout).unwrap();
    let (global, project) = listed.split_once("Project extensions:").unwrap();
    for (group, name, badges) in [
        (global, "both-ext", "[on] global [shadowed by project]"),
        (global, "web_fetch", "[on] official"),
        (project, "both-ext", "[on] project [untrusted]"),
        (project, "agents-ext", "[on] project-ro [untrusted]"),
    ] {
        let row = group.lines().find(|line| line.contains(name)).unwrap();
        assert!(row.trim_end().ends_with(badges), "{name}: {listed}");
    }
    let rows = global.lines().filter(|line| line.contains("web_fetch"));
    assert_eq!(rows.count(), 1, "{listed}");

    for (name, source) in [
        ("both-ext", "(source: project)"),
        ("agents-ext", "(source: project-ro)"),
        ("web_fetch", "(source: official)"),
    ] {
        let config = fixture.run_lh(&["ext", "config", name]);
        let config = String::from_utf8(config.stdout).unwrap();
        assert!(config.contains(source), "{config}");
    }
}
