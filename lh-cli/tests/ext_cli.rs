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

fn init_git_extension(dir: &Path, name: &str, version: &str) -> String {
    fs::create_dir_all(dir).unwrap();
    fs::write(
        dir.join("extension.toml"),
        format!(
            "name = \"{name}\"\nversion = \"{version}\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n"
        ),
    )
    .unwrap();
    fs::write(
        dir.join("main.lua"),
        "error('must never execute during install')\n",
    )
    .unwrap();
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
fn help_lists_extension_and_exec_commands_without_a_session() {
    let fixture = CliFixture::new("help");
    let out = fixture.run_lh(&["--help"]);
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("install"));
    assert!(stdout.contains("list"));
    assert!(stdout.contains("remove"));
    assert!(stdout.contains("ext new"));
    assert!(stdout.contains("exec"));
    assert!(!fixture.root.join(".agents/sessions").exists());
}

#[test]
fn ext_new_install_list_and_remove_local_and_project_work_without_sessions() {
    let fixture = CliFixture::new("local");

    let scaffold = fixture.run_lh(&["ext", "new", "./sample-ext"]);
    assert!(
        scaffold.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&scaffold.stderr)
    );
    assert!(fixture.root.join("sample-ext/extension.toml").is_file());
    assert!(fixture.root.join("sample-ext/main.lua").is_file());
    assert!(!fixture.root.join(".agents/sessions").exists());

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

    let remove_user = fixture.run_lh(&["remove", "sample-ext"]);
    assert!(remove_user.status.success());
    assert!(
        !fixture
            .home
            .join(".local/share/lh/extensions/sample-ext")
            .exists()
    );

    let remove_project = fixture.run_lh(&["remove", "sample-ext", "--local"]);
    assert!(remove_project.status.success());
    assert!(
        !fixture
            .root
            .join(".agents/extensions/sample-ext")
            .exists()
    );

    let empty = fixture.run_lh(&["list"]);
    assert!(empty.status.success());
    assert!(String::from_utf8_lossy(&empty.stdout).contains("no extensions installed"));
}

#[test]
fn git_install_records_provenance_without_executing_code_and_removes_by_source() {
    let fixture = CliFixture::new("git");
    let repo = fixture.base.join("git-ext");
    let sha = init_git_extension(&repo, "git-tool", "1.4.0");
    let spec = format!("git:file://{}@v1", repo.display());

    let install = fixture.run_lh(&["install", &spec]);
    assert!(
        install.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&install.stderr)
    );
    let stdout = String::from_utf8_lossy(&install.stdout);
    assert!(stdout.contains("git-tool"));
    assert!(stdout.contains(&sha[..12]));

    let list = fixture.run_lh(&["list"]);
    assert!(list.status.success());
    let listed = String::from_utf8_lossy(&list.stdout);
    assert!(listed.contains("git-tool 1.4.0"));
    assert!(listed.contains(&spec));
    assert!(listed.contains(&sha[..12]));

    let remove = fixture.run_lh(&["remove", &spec]);
    assert!(
        remove.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&remove.stderr)
    );
    assert!(
        !fixture
            .home
            .join(".local/share/lh/extensions/git-tool")
            .exists()
    );
}

#[test]
fn ext_check_is_absent() {
    let fixture = CliFixture::new("no-check");
    let out = fixture.run_lh(&["ext", "check", "./anything"]);
    assert!(!out.status.success());
    assert_eq!(out.status.code(), Some(2));
}
