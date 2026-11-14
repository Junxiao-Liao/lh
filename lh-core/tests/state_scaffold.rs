//! Acceptance tests for roadmap step 1.1: the project state scaffold.
//!
//! Run with `cargo test -p lh-core --test state_scaffold -- --nocapture
//! --test-threads=1` to see the tree listing and `git status` output each test
//! prints.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use lh_core::testing::project_state::{ensure_state_tree, resolve_workspace_root};

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock before the Unix epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("lh-state-scaffold-{name}-{unique}"));
        fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let fixture = Self { root };
        fs::create_dir_all(fixture.path().join("work")).unwrap();
        let status = Command::new("git")
            .args(["init", "-q"])
            .current_dir(fixture.path())
            .status()
            .expect("git is installed");
        assert!(status.success(), "git init failed");
        fixture
    }

    fn path(&self) -> &Path {
        &self.root
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, contents).unwrap();
    }

    fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.root.join(relative)).unwrap()
    }

    fn git_status(&self) -> String {
        let output = Command::new("git")
            .args(["status", "--porcelain"])
            .current_dir(self.path())
            .output()
            .expect("git is installed");
        assert!(output.status.success(), "git status failed");
        String::from_utf8(output.stdout).unwrap()
    }

    fn listing(&self) -> Vec<String> {
        let mut entries = Vec::new();
        collect(&self.root, "", &mut entries);
        entries.sort();
        entries
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn collect(directory: &Path, prefix: &str, entries: &mut Vec<String>) {
    for entry in fs::read_dir(directory).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().to_string_lossy().into_owned();
        let relative = format!("{prefix}{name}");
        if entry.file_type().unwrap().is_dir() {
            if name == ".git" {
                continue;
            }
            entries.push(format!("{relative}/"));
            collect(&entry.path(), &format!("{relative}/"), entries);
        } else {
            entries.push(relative);
        }
    }
}

fn print_artifact(fixture: &Fixture) {
    println!("workspace root: {}", fixture.path().display());
    println!("tree:");
    for entry in fixture.listing() {
        println!("  {entry}");
    }
    println!("git status --porcelain:");
    let status = fixture.git_status();
    if status.is_empty() {
        println!("  (clean)");
    } else {
        print!("{status}");
    }
}

#[test]
fn state_scaffold_fresh_directory_gains_tree_and_clean_status() {
    let fixture = Fixture::new("fresh");
    let root = resolve_workspace_root(fixture.path()).unwrap();
    assert_eq!(
        root,
        fixture.path(),
        "a directory without AGENTS.md is its own root"
    );

    let agents = ensure_state_tree(&root).unwrap();
    assert_eq!(agents, root.join(".agents"));

    for directory in ["sessions", "cache"] {
        let ignore = format!(".agents/{directory}/.gitignore");
        assert_eq!(
            fixture.read(&ignore),
            "*\n",
            "{ignore} must self-ignore the directory"
        );
    }
    assert_eq!(
        fixture.read(".agents/.gitignore"),
        ".gitignore\nconfig.db*\n"
    );
    assert!(
        !root.join(".agents/permissions").exists(),
        "the scaffold must not create a permissions directory"
    );

    print_artifact(&fixture);
    assert_eq!(
        fixture.git_status(),
        "",
        "the fresh scaffold must leave git status clean"
    );
}

#[test]
fn state_scaffold_existing_agents_content_is_preserved() {
    let fixture = Fixture::new("existing");
    fixture.write("AGENTS.md", "# Fixture project\n");
    fixture.write(
        ".agents/skills/demo/SKILL.md",
        "---\nname: demo\n---\n\nBody.\n",
    );
    fixture.write(".agents/.gitignore", "# project rules\ncustom.dat\n");

    let root = resolve_workspace_root(&fixture.path().join("work")).unwrap();
    assert_eq!(root, fixture.path(), "the nearest AGENTS.md ancestor wins");

    ensure_state_tree(&root).unwrap();

    assert_eq!(
        fixture.read(".agents/.gitignore"),
        "# project rules\ncustom.dat\n"
    );
    assert_eq!(
        fixture.read(".agents/skills/demo/SKILL.md"),
        "---\nname: demo\n---\n\nBody.\n"
    );
    for directory in ["sessions", "cache"] {
        assert!(
            root.join(".agents").join(directory).is_dir(),
            "{directory} is created"
        );
    }
    assert!(
        !root.join(".agents/permissions").exists(),
        "the scaffold must not create a permissions directory"
    );
    assert_eq!(fixture.read(".agents/cache/.gitignore"), "*\n");

    print_artifact(&fixture);
}

#[test]
fn state_scaffold_nearest_agents_md_selects_the_root() {
    let fixture = Fixture::new("nested");
    fixture.write("AGENTS.md", "outer\n");
    fixture.write("sub/AGENTS.md", "inner\n");
    fixture.write("sub/deep/keep.txt", "x\n");

    let inner = resolve_workspace_root(&fixture.path().join("sub/deep")).unwrap();
    assert_eq!(inner, fixture.path().join("sub"));
    let outer = resolve_workspace_root(&fixture.path().join("work")).unwrap();
    assert_eq!(outer, fixture.path());

    print_artifact(&fixture);
}
