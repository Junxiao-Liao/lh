use lh_e2e::failure_details::ShownCommand;
use std::{fs, path::Path, process::Output};

use super::{UpdateFixture, sha256_hex};

const TOOL: &str = "register_tool(\"demo\", \"demo\", {}, function() return \"ok\" end)\n";

fn write_extension(directory: &Path, name: &str, version: &str) {
    fs::create_dir_all(directory).unwrap();
    fs::write(
        directory.join("extension.toml"),
        format!(
            "name = \"{name}\"\nversion = \"{version}\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n"
        ),
    )
    .unwrap();
    fs::write(directory.join("main.lua"), TOOL).unwrap();
}

fn run(fixture: &UpdateFixture, arguments: &[&str]) -> Output {
    fixture
        .command(arguments)
        .current_dir(&fixture.base)
        .env("GIT_ASKPASS", "")
        .env("SSH_ASKPASS", "")
        .shown_output()
        .unwrap()
}

fn printed(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn error_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn run_successfully(fixture: &UpdateFixture, arguments: &[&str]) -> String {
    let output = run(fixture, arguments);
    assert!(
        output.status.success(),
        "{arguments:?}: {}",
        error_text(&output)
    );
    printed(&output)
}

#[test]
fn installing_the_same_source_again_updates_it_and_another_source_is_named() {
    let fixture = UpdateFixture::new("install-again");
    let source = fixture.base.join("tool");
    write_extension(&source, "tool", "0.1.0");
    run_successfully(&fixture, &["install", "./tool"]);
    write_extension(&source, "tool", "0.2.0");
    run_successfully(&fixture, &["install", "./tool"]);
    let installed = fixture.roots().global_extensions_dir().join("tool");
    let manifest = || fs::read_to_string(installed.join("extension.toml")).unwrap();
    assert!(manifest().contains("0.2.0"));

    write_extension(&fixture.base.join("other"), "tool", "9.0.0");
    let refused = run(&fixture, &["install", "./other"]);
    assert_eq!(refused.status.code(), Some(1));
    let expected = format!(
        "already installed in global scope from {}",
        fs::canonicalize(&source).unwrap().display()
    );
    assert!(
        error_text(&refused).contains(&expected),
        "{}",
        error_text(&refused)
    );
    assert!(manifest().contains("0.2.0"));
}

#[test]
fn updating_goes_on_after_an_extension_that_cannot_be_reached() {
    let fixture = UpdateFixture::new("sync-goes-on");
    for name in ["a_gone", "b_stays"] {
        write_extension(&fixture.base.join(name), name, "0.1.0");
        run_successfully(&fixture, &["install", &format!("./{name}")]);
    }
    fs::remove_dir_all(fixture.base.join("a_gone")).unwrap();
    write_extension(&fixture.base.join("b_stays"), "b_stays", "0.2.0");

    let synced = run(&fixture, &["ext", "sync"]);
    assert_eq!(synced.status.code(), Some(1));
    assert!(printed(&synced).contains("b_stays (global): updated"));
    assert!(!printed(&synced).contains("a_gone"));
    let failures = error_text(&synced);
    assert!(
        failures.contains("a_gone (global) was not updated: "),
        "{failures}"
    );
    assert!(run(&fixture, &["remove", "a_gone"]).status.success());
    run_successfully(&fixture, &["ext", "sync"]);
}

#[cfg(unix)]
#[test]
fn links_inside_an_extension_are_copied_and_the_others_are_named() {
    use std::os::unix::fs::symlink;

    let fixture = UpdateFixture::new("extension-links");
    let source = fixture.base.join("linked");
    write_extension(&source, "linked", "0.1.0");
    fs::rename(source.join("main.lua"), source.join("real.lua")).unwrap();
    symlink("real.lua", source.join("main.lua")).unwrap();
    fs::create_dir(source.join("data")).unwrap();
    fs::write(source.join("data/words.txt"), "words").unwrap();
    symlink("data", source.join("same_data")).unwrap();
    symlink("..", source.join("data/circle")).unwrap();
    symlink("/etc/hostname", source.join("outside")).unwrap();
    symlink("missing", source.join("broken")).unwrap();

    let output = run_successfully(&fixture, &["install", "./linked"]);
    let left_out = "not copied, because these links lead out of the extension, in a circle or nowhere: broken, data/circle, outside, same_data/circle";
    assert!(output.contains(left_out), "{output}");
    let installed = fixture.roots().global_extensions_dir().join("linked");
    for (name, content) in [("main.lua", TOOL), ("same_data/words.txt", "words")] {
        assert!(
            fs::symlink_metadata(installed.join(name))
                .unwrap()
                .is_file()
        );
        assert_eq!(fs::read_to_string(installed.join(name)).unwrap(), content);
    }
    assert!(!installed.join("outside").exists());
    run_successfully(&fixture, &["ext", "verify", "./linked"]);

    fs::write(fixture.base.join("secret.lua"), TOOL).unwrap();
    fs::remove_file(source.join("main.lua")).unwrap();
    symlink("../secret.lua", source.join("main.lua")).unwrap();
    for arguments in [
        ["install", "./linked"].as_slice(),
        &["ext", "verify", "./linked"],
    ] {
        let refused = run(&fixture, arguments);
        assert!(!refused.status.success(), "{arguments:?}");
        let error = error_text(&refused);
        assert!(
            error.contains("needs main.lua, but that is a link that leads out"),
            "{error}"
        );
    }
}

#[test]
fn a_git_address_needs_no_owner_and_git_never_asks_without_a_terminal() {
    let fixture = UpdateFixture::new("git-address");
    let server = lh_e2e::fixtures::MockWebBackendServer::start(|_| {
        lh_e2e::fixtures::WebReply::raw_json(401, "{}")
            .with_header("www-authenticate", "Basic realm=\"private\"")
    });
    let address = format!("{}/tool.git", server.base_url());
    let refused = run(&fixture, &["install", &address]);
    assert_eq!(refused.status.code(), Some(1));
    let error = error_text(&refused);
    assert!(
        error.contains(&format!("git clone {address} failed")),
        "{error}"
    );
    assert!(error.contains("terminal prompts disabled"), "{error}");

    let short_form = run(&fixture, &["install", "git:example.com/tool"]);
    assert!(error_text(&short_form).contains("is neither a directory nor a git address"));
}

#[cfg(unix)]
#[test]
fn git_asks_for_a_password_in_a_terminal() {
    use std::time::Duration;

    let fixture = UpdateFixture::new("git-password");
    let server = lh_e2e::fixtures::MockWebBackendServer::start(|_| {
        lh_e2e::fixtures::WebReply::raw_json(401, "{}")
            .with_header("www-authenticate", "Basic realm=\"private\"")
    });
    let address = format!("{}/tool.git", server.base_url());
    let environment = [("GIT_ASKPASS", ""), ("SSH_ASKPASS", "")];
    let mut pty = fixture.spawn_in_terminal(100, &["install", &address], &environment);
    let wait = Duration::from_secs(15);
    pty.read_until("Username for", wait).unwrap();
    pty.write("someone\n").unwrap();
    pty.read_until("Password for", wait).unwrap();
    pty.write("wrong\n").unwrap();
    assert!(!pty.wait_for_exit(wait).unwrap().success());
    assert!(
        server
            .requests()
            .iter()
            .any(|request| request.header("authorization").is_some())
    );
}

#[test]
fn inspect_finds_the_extension_of_the_project_first_and_lists_every_file() {
    let fixture = UpdateFixture::new("inspect-scopes");
    let source = fixture.base.join("both");
    write_extension(&source, "both", "0.1.0");
    run_successfully(&fixture, &["install", "./both"]);
    write_extension(&source, "both", "0.2.0");
    for number in 0..250 {
        fs::write(source.join(format!("file{number:03}.txt")), "").unwrap();
    }
    run_successfully(&fixture, &["install", "./both", "--local"]);

    let first = run_successfully(&fixture, &["ext", "inspect", "both"]);
    assert!(
        first.contains("both 0.2.0") && first.contains("scope: project"),
        "{first}"
    );
    assert!(first.contains("file249.txt"), "{first}");
    let global = run_successfully(&fixture, &["ext", "inspect", "both", "--global"]);
    assert!(
        global.contains("both 0.1.0") && global.contains("scope: global"),
        "{global}"
    );
    run_successfully(&fixture, &["remove", "both"]);
    let missing = run(&fixture, &["ext", "inspect", "both", "--global"]);
    assert!(error_text(&missing).contains("extension both is not installed (global)"));
    let nowhere = run(&fixture, &["ext", "inspect", "nothing"]);
    assert!(error_text(&nowhere).contains("extension nothing is not installed (project, global)"));
}

fn content_hash(files: &[(&str, &str)]) -> String {
    let hashed: Vec<u8> = files
        .iter()
        .flat_map(|(name, content)| {
            [
                name.as_bytes().to_vec(),
                vec![0],
                (content.len() as u64).to_le_bytes().to_vec(),
                content.as_bytes().to_vec(),
            ]
        })
        .flatten()
        .collect();
    sha256_hex(&hashed)
}

fn pretend_older_version(fixture: &UpdateFixture, name: &str) {
    let directory = fixture.roots().global_extensions_dir().join(name);
    let old_script = "return {}\n";
    let manifest = fs::read_to_string(directory.join("extension.toml")).unwrap();
    fs::write(directory.join("main.lua"), old_script).unwrap();
    let state_file = fixture.roots().official_extensions_state_file();
    let mut state: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&state_file).unwrap()).unwrap();
    state["synced_version"] = "0.0.1".into();
    state["extensions"][name] = serde_json::json!({
        "version": "0.0.1",
        "content_hash": content_hash(&[("extension.toml", &manifest), ("main.lua", old_script)]),
    });
    fs::write(state_file, state.to_string()).unwrap();
}

#[test]
fn additional_files_do_not_stop_the_update_of_a_shipped_extension() {
    let fixture = UpdateFixture::new("shipped-extension");
    run_successfully(&fixture, &["install", "official"]);
    let extensions = fixture.roots().global_extensions_dir();
    let shipped = fs::read_to_string(extensions.join("web_fetch/main.lua")).unwrap();
    pretend_older_version(&fixture, "web_fetch");
    pretend_older_version(&fixture, "web_search");
    fs::write(extensions.join("web_fetch/.DS_Store"), "cache").unwrap();
    fs::create_dir(extensions.join("web_fetch/notes")).unwrap();
    fs::write(extensions.join("web_fetch/notes/mine.md"), "my note").unwrap();
    fs::write(
        extensions.join("web_search/main.lua"),
        "return { mine = 1 }\n",
    )
    .unwrap();

    let updated = run_successfully(&fixture, &["ext", "sync", "--official"]);
    assert!(
        updated.contains("updated official extensions: web_fetch"),
        "{updated}"
    );
    assert!(
        updated.contains("because you edited them: web_search"),
        "{updated}"
    );
    let read = |path: &str| fs::read_to_string(extensions.join(path)).unwrap();
    assert_eq!(read("web_fetch/main.lua"), shipped);
    assert_eq!(read("web_fetch/notes/mine.md"), "my note");
    assert_eq!(read("web_search/main.lua"), "return { mine = 1 }\n");

    let listed = run_successfully(&fixture, &["ext", "list"]);
    let marked: Vec<&str> = listed
        .lines()
        .filter(|line| line.contains("[changed by you, not updated]"))
        .collect();
    assert!(
        matches!(marked[..], [line] if line.contains("web_search")),
        "{listed}"
    );

    run_successfully(&fixture, &["install", "official:web_search"]);
    let listed = run_successfully(&fixture, &["ext", "list"]);
    assert!(!listed.contains("not updated"), "{listed}");
}
