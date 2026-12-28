use lh_e2e::failure_details::ShownCommand;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use lh_core::api::project_state::resolve_workspace_root;
use lh_e2e::{
    fixtures::{TestFixture, days_ago_ms, execute_statements},
    mock_llm::{MockLlmServer, MockTurnReply, tool_output},
};
use serde_json::{Value, json};

const PAGE: &str = "the page text that the run kept";

struct OldRun<'a> {
    id: &'a str,
    table: &'a str,
    question: &'a str,
    report: Option<&'a str>,
    age_days: i64,
}

fn text_reply(text: &str) -> MockTurnReply {
    MockTurnReply::Text {
        text: text.to_owned(),
        delay_ms: 0,
    }
}

async fn write_old_run(directory: &Path, run: &OldRun<'_>) -> PathBuf {
    let passages = directory.join(run.id).join("passages");
    fs::create_dir_all(&passages).unwrap();
    fs::write(passages.join("p-1.txt"), PAGE).unwrap();
    let database = directory.join(format!("{}.db", run.id));
    let report = run
        .report
        .map_or_else(|| "NULL".to_owned(), |report| format!("'{report}'"));
    let updated_at_ms = days_ago_ms(run.age_days);
    execute_statements(
        &database,
        &[
            &format!(
                "CREATE TABLE {} (run_id TEXT NOT NULL PRIMARY KEY, question TEXT NOT NULL, state TEXT NOT NULL, report_markdown TEXT, updated_at_ms INTEGER NOT NULL)",
                run.table
            ),
            &format!(
                "INSERT INTO {} VALUES ('{}', '{}', 'completed', {report}, {updated_at_ms})",
                run.table, run.id, run.question
            ),
        ],
    )
    .await;
    let last_used = SystemTime::now() - Duration::from_hours(24 * run.age_days as u64);
    File::options()
        .write(true)
        .open(&database)
        .unwrap()
        .set_modified(last_used)
        .unwrap();
    database
}

fn storage(fixture: &TestFixture, args: &[&str]) -> String {
    let output = fixture.run_lh(&[&["storage"], args].concat());
    assert!(
        output.status.success(),
        "lh storage {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn files_below(directory: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .flat_map(|entry| {
            let path = entry.path();
            if path.is_dir() {
                files_below(&path)
            } else {
                BTreeMap::from([(path.clone(), fs::read(&path).unwrap())])
            }
        })
        .collect()
}

async fn project_with_two_old_runs(tag: &str) -> (TestFixture, [PathBuf; 2]) {
    let fixture = TestFixture::new(tag);
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start_texts(vec![text_reply("hello")]);
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    fixture
        .configure_key_async("storage.max_project_bytes", "4194304")
        .await;
    let mut databases = Vec::new();
    for id in ["deep-research-1-a", "deep-research-2-b"] {
        let run = OldRun {
            id,
            table: "deep_research_run",
            question: "why is the sky blue",
            report: Some("# Sky"),
            age_days: 400,
        };
        databases.push(write_old_run(&fixture.deep_research_dir(), &run).await);
        fs::write(
            fixture
                .deep_research_dir()
                .join(id)
                .join("passages/p-2.txt"),
            vec![b'x'; 5 * 1024 * 1024],
        )
        .unwrap();
    }
    fixture.run_exec(&["--json", "say hello"]);
    let metadata = fs::read(fixture.project_paths().root().join("workspace.json")).unwrap();
    let metadata: Value = serde_json::from_slice(&metadata).unwrap();
    assert!(!metadata["last_gc_ms"].is_null(), "the daily cleanup ran");
    (fixture, databases.try_into().unwrap())
}

#[tokio::test]
async fn old_deep_research_runs_stay_until_the_person_asks_for_their_removal() {
    let (fixture, [first, second]) = project_with_two_old_runs("old-research-kept").await;
    let session = fixture.only_session_id();

    assert_eq!(storage(&fixture, &["prune"]).trim(), "nothing to remove");
    assert_eq!(
        storage(&fixture, &["prune", "--all-projects"]).trim(),
        "nothing to remove"
    );
    assert!(first.is_file() && second.is_file());
    assert!(fixture.session_db(&session).is_file());

    let status = storage(&fixture, &["status"]);
    let directory = fixture.deep_research_dir().display().to_string();
    assert!(
        status.contains("deep research runs 2, 10.") && status.contains(&directory),
        "{status}"
    );
    assert!(
        status.contains("`lh storage reports`")
            && status.contains("`lh storage prune --deep-research`"),
        "{status}"
    );
    let status = storage(&fixture, &["status", "--all-projects"]);
    assert!(
        status.contains("`lh storage reports` in its directory")
            && status.contains("`lh storage prune --deep-research --all-projects`"),
        "{status}"
    );

    let preview = storage(&fixture, &["prune", "--deep-research", "--dry-run"]);
    assert!(
        preview.starts_with("would free 10.") && preview.contains(" MB: deep research runs 2"),
        "{preview}"
    );
    assert!(first.is_file() && second.is_file());

    let mut lock_name = second.clone().into_os_string();
    lock_name.push(".lock");
    let used_by_another_lh = File::create(lock_name).unwrap();
    used_by_another_lh.lock().unwrap();
    let pruned = storage(&fixture, &["prune", "--deep-research"]);
    assert!(
        pruned.contains("deep research runs 1\n")
            && pruned.contains("deep research runs 1 kept because a running lh uses them"),
        "{pruned}"
    );
    assert!(!first.exists() && !first.with_extension("").exists());
    assert!(second.is_file() && second.with_extension("").is_dir());
    drop(used_by_another_lh);

    let elsewhere = fixture.root.join("elsewhere");
    fs::create_dir_all(elsewhere.join(".git")).unwrap();
    let pruned = fixture
        .command(&["storage", "prune", "--deep-research", "--all-projects"])
        .current_dir(&elsewhere)
        .shown_output()
        .unwrap();
    let pruned = String::from_utf8_lossy(&pruned.stdout).into_owned();
    assert!(pruned.contains("deep research runs 1"), "{pruned}");
    assert!(files_below(&fixture.deep_research_dir()).is_empty());
    assert!(fixture.session_db(&session).is_file());
    assert!(!storage(&fixture, &["status"]).contains("deep research"));
}

#[tokio::test]
async fn runs_in_the_directory_that_lh_only_reads_are_shown_and_never_removed() {
    let fixture = TestFixture::new("old-research-read-only");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start_texts(vec![text_reply("hello")]);
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    let agents = fixture.root.join(".agents");
    for (name, table) in [
        ("deep_research", "deep_research_run"),
        ("research", "research_run"),
    ] {
        let run = OldRun {
            id: "deep-research-1-a",
            table,
            question: "why is the sky blue",
            report: Some("# Sky"),
            age_days: 400,
        };
        write_old_run(&agents.join(name), &run).await;
    }
    let ends = ["deep_research", "research"]
        .map(|name| Path::new(".agents").join(name).display().to_string());
    let before = files_below(&agents);

    let first_status = storage(&fixture, &["status"]);
    fixture.run_exec(&["--json", "say hello"]);
    for status in [
        first_status,
        storage(&fixture, &["status"]),
        storage(&fixture, &["status", "--all-projects"]),
    ] {
        for end in &ends {
            assert!(
                status.lines().any(|line| {
                    line.starts_with("  deep research runs 1, ") && line.ends_with(end)
                }),
                "{status}"
            );
        }
        assert!(
            status.contains("`lh storage reports`") && !status.contains("--deep-research"),
            "{status}"
        );
    }

    assert_eq!(storage(&fixture, &["prune"]).trim(), "nothing to remove");
    for arguments in [
        ["prune", "--deep-research", "--dry-run"],
        ["prune", "--deep-research", "--all-projects"],
    ] {
        let pruned = storage(&fixture, &arguments);
        let lines: Vec<&str> = pruned.lines().collect();
        assert_eq!(
            (lines[0], lines.len()),
            ("nothing to remove", 3),
            "{pruned}"
        );
        for (line, end) in lines[1..].iter().zip(&ends) {
            assert!(
                line.starts_with("deep research runs 1 kept because lh only reads ")
                    && line.ends_with(end),
                "{pruned}"
            );
        }
    }
    assert_eq!(files_below(&agents), before, ".agents is only read");
}

#[tokio::test]
async fn reports_of_every_earlier_version_can_be_listed_and_printed() {
    let fixture = TestFixture::new("old-research-reports");
    fixture.suppress_official_extensions();
    fixture.ensure_databases_initialized();
    assert_eq!(
        storage(&fixture, &["reports"]).trim(),
        "no deep research runs in this project"
    );

    let agents = fixture.root.join(".agents");
    for (directory, run) in [
        (
            agents.join("research"),
            OldRun {
                id: "research-1-a",
                table: "research_run",
                question: "why is the sea salty",
                report: Some("# Sea\n\nIt is salty."),
                age_days: 300,
            },
        ),
        (
            agents.join("deep_research"),
            OldRun {
                id: "deep-research-2-b",
                table: "deep_research_run",
                question: "why is\n  the \u{1b}[31mgrass\u{7} green",
                report: None,
                age_days: 200,
            },
        ),
        (
            fixture.deep_research_dir(),
            OldRun {
                id: "deep-research-3-c",
                table: "deep_research_run",
                question: "why is the sky blue",
                report: Some("# Sky\n\n\tIt is \u{1b}]0;title\u{7}blue.\u{9b}2J"),
                age_days: 100,
            },
        ),
    ] {
        write_old_run(&directory, &run).await;
    }
    let damaged = agents.join("deep_research").join("deep-research-4-d.db");
    fs::write(&damaged, "not a database").unwrap();
    let damaged = resolve_workspace_root(&fixture.root)
        .unwrap()
        .join(".agents")
        .join("deep_research")
        .join("deep-research-4-d.db");
    let before = files_below(&agents);

    let list = storage(&fixture, &["reports"]);
    let rows: Vec<&str> = list.lines().collect();
    assert_eq!(rows.len(), 4, "{list}");
    assert!(
        rows[0].starts_with("deep-research-3-c") && rows[0].ends_with("why is the sky blue"),
        "{list}"
    );
    assert!(
        rows[1].starts_with("deep-research-2-b")
            && rows[1].ends_with("why is the [31mgrass green (no report)"),
        "{list}"
    );
    assert!(
        rows[2].starts_with("research-1-a") && rows[2].ends_with("why is the sea salty"),
        "{list}"
    );
    assert_eq!(rows[3], format!("cannot read {}", damaged.display()));

    for (id, report) in [
        ("deep-research-3-c", "# Sky\n\n\tIt is ]0;titleblue.2J"),
        ("research-1-a", "# Sea\n\nIt is salty."),
    ] {
        assert_eq!(storage(&fixture, &["reports", id]).trim_end(), report);
    }
    for (id, reason) in [
        (
            "deep-research-2-b",
            "the deep research run deep-research-2-b has no report",
        ),
        ("deep-research-4-d", rows[3]),
        ("nothing", "no deep research run nothing in this project"),
    ] {
        let refused = fixture.run_lh(&["storage", "reports", id]);
        assert_eq!(refused.status.code(), Some(1));
        let error = String::from_utf8_lossy(&refused.stderr).into_owned();
        assert!(error.contains(reason), "{error}");
    }

    assert_eq!(files_below(&agents), before, ".agents is only read");
    let staging = fixture.roots().staging_dir();
    assert!(
        files_below(&staging).is_empty(),
        "no private copy is left behind"
    );
}

#[tokio::test]
async fn a_page_that_an_old_run_kept_is_read_without_asking() {
    let fixture = TestFixture::new("old-research-page");
    fixture.suppress_official_extensions();
    let run = OldRun {
        id: "deep-research-1-a",
        table: "deep_research_run",
        question: "why is the sky blue",
        report: Some("# Sky"),
        age_days: 10,
    };
    let database = write_old_run(&fixture.deep_research_dir(), &run).await;
    let page = database.with_extension("").join("passages/p-1.txt");
    let read = |call_id: &str, path: &Path| MockTurnReply::ToolCall {
        call_id: call_id.to_owned(),
        name: "read".to_owned(),
        args: json!({ "path": path }),
    };
    let server = MockLlmServer::start(
        vec![
            read("page", &page),
            read("database", &database),
            text_reply("read"),
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    fixture.run_exec_raw(&["--json", "read the page"], None, &[]);
    assert!(tool_output(&server, "page").contains(PAGE));
}
