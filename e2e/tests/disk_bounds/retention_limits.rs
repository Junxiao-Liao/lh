use std::{fs, path::PathBuf};

use lh_e2e::fixtures::{TestFixture, days_ago_ms, execute_statements};

fn prune(fixture: &TestFixture, args: &[&str]) -> String {
    let output = fixture.run_lh(&[&["storage", "prune"], args].concat());
    assert!(
        output.status.success(),
        "lh storage prune {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

struct SecondProject {
    root: PathBuf,
    config_db: PathBuf,
    session_db: PathBuf,
}

async fn copy_as_second_project(fixture: &TestFixture, id: &str) -> SecondProject {
    let root = fixture.root.join("second");
    fs::create_dir_all(root.join(".git")).unwrap();
    let paths = fixture.project_paths_for(&root);
    fs::create_dir_all(paths.root().join("sessions")).unwrap();
    fs::copy(fixture.project_config_db(), paths.config_database()).unwrap();
    let session_db = paths.root().join("sessions").join(format!("{id}.db"));
    fs::copy(fixture.session_db(id), &session_db).unwrap();
    SecondProject {
        root,
        config_db: paths.config_database(),
        session_db,
    }
}

#[tokio::test]
async fn pruning_all_projects_uses_the_limits_that_each_project_is_configured_with() {
    let fixture = TestFixture::new("retention-limits");
    fixture.ensure_databases_initialized_async().await;
    fixture.seed_session("s-long-kept", days_ago_ms(200)).await;
    let second = copy_as_second_project(&fixture, "s-long-kept").await;
    execute_statements(
        &fixture.global_config_db(),
        &["INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('storage.max_session_age_days', '1000', 1), ('theme', '16-color', 1)"],
    )
    .await;

    let kept = prune(&fixture, &["--all-projects"]);
    assert_eq!(kept.trim(), "nothing to remove");
    assert!(fixture.session_db("s-long-kept").is_file());
    assert!(second.session_db.is_file(), "{}", second.root.display());

    execute_statements(
        &second.config_db,
        &["INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('storage.max_session_age_days', '30', 1)"],
    )
    .await;
    let pruned = prune(&fixture, &["--all-projects"]);
    assert!(
        pruned.starts_with("freed ") && pruned.contains(": sessions 1"),
        "{pruned}"
    );
    assert!(fixture.session_db("s-long-kept").is_file());
    assert!(!second.session_db.exists(), "{}", second.root.display());
}

#[tokio::test]
async fn a_project_whose_settings_cannot_be_read_is_not_pruned() {
    let fixture = TestFixture::new("retention-unreadable");
    fixture.ensure_databases_initialized_async().await;
    fixture.seed_session("s-old", days_ago_ms(200)).await;
    let second = copy_as_second_project(&fixture, "s-old").await;
    execute_statements(
        &fixture.project_config_db(),
        &["INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('storage.max_session_age_days', 'a year', 1)"],
    )
    .await;
    execute_statements(
        &second.config_db,
        &["INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('storage.max_session_age_days', '90', 1)"],
    )
    .await;

    let refused = fixture.run_lh(&["storage", "prune"]);
    let error = String::from_utf8_lossy(&refused.stderr).into_owned();
    assert_eq!(refused.status.code(), Some(1), "{error}");
    assert!(error.contains("storage.max_session_age_days"), "{error}");
    assert!(fixture.session_db("s-old").is_file());

    let pruned = prune(&fixture, &["--all-projects"]);
    let key = fixture.project_paths().workspace_key().to_owned();
    assert!(pruned.contains(": sessions 1"), "{pruned}");
    assert!(
        pruned.contains(&format!("project {key} skipped")),
        "{pruned}"
    );
    assert!(fixture.session_db("s-old").is_file());
    assert!(!second.session_db.exists());
}
