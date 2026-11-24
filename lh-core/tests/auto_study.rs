#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use lh_core::{
    AutoStudy, ConfigurationError, WriteScope, bootstrap,
    testing::project_state::ensure_state_tree,
    testing::store::TimestampMs,
    testing::tools::{ApprovalMode, ApprovalModeKey, GrantColumns},
};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

struct Fixture {
    root: PathBuf,
    home: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!(
            "lh-auto-study-{}-{time}-{serial}",
            std::process::id()
        ));
        let root = base.join("project");
        let home = base.join("home");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&home).unwrap();
        ensure_state_tree(&root).unwrap();
        Self { root, home }
    }

    fn project_database_path(&self) -> PathBuf {
        self.root.join(".agents/config.db")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(base) = self.root.parent() {
            let _ = fs::remove_dir_all(base);
        }
    }
}

#[tokio::test]
async fn auto_study_defaults_to_ask_without_creating_a_database() {
    let fixture = Fixture::new();
    let project = bootstrap::open_project_database(&fixture.root);
    let store = bootstrap::open_auto_study_store(project);

    assert_eq!(store.read().await.unwrap(), AutoStudy::Ask);
    assert!(!fixture.project_database_path().exists());
}

#[tokio::test]
async fn auto_study_dismissal_persists_across_reopen_and_can_be_updated() {
    let fixture = Fixture::new();
    let store = bootstrap::open_auto_study_store(bootstrap::open_project_database(&fixture.root));

    store.record(AutoStudy::Never, TimestampMs(10)).await.unwrap();
    assert!(fixture.project_database_path().exists());
    assert_eq!(store.read().await.unwrap(), AutoStudy::Never);

    let reopened = bootstrap::open_auto_study_store(bootstrap::open_project_database(&fixture.root));
    assert_eq!(reopened.read().await.unwrap(), AutoStudy::Never);

    reopened.record(AutoStudy::Ask, TimestampMs(20)).await.unwrap();
    let third = bootstrap::open_auto_study_store(bootstrap::open_project_database(&fixture.root));
    assert_eq!(third.read().await.unwrap(), AutoStudy::Ask);
}

#[tokio::test]
async fn auto_study_state_shares_the_project_database_outside_configuration_keys() {
    let fixture = Fixture::new();
    let project = bootstrap::open_project_database(&fixture.root);
    let user = bootstrap::open_user_database(&fixture.home);
    let mut writer = bootstrap::open_configuration_writer(project.clone(), user, Vec::new())
        .await
        .unwrap();
    let grants = bootstrap::open_project_grants(project.clone());
    let auto_study = bootstrap::open_auto_study_store(project);

    let error = writer
        .set("approval.auto_study", "never", WriteScope::Project, TimestampMs(1))
        .await
        .unwrap_err();
    assert!(matches!(error, ConfigurationError::UnknownKey { .. }));

    auto_study.record(AutoStudy::Never, TimestampMs(2)).await.unwrap();
    writer
        .set("approval.mode", "auto", WriteScope::Project, TimestampMs(3))
        .await
        .unwrap();
    grants
        .record(&GrantColumns::command("git", "status", "/work"), TimestampMs(4))
        .await
        .unwrap();

    assert_eq!(auto_study.read().await.unwrap(), AutoStudy::Never);
    assert_eq!(
        ApprovalModeKey::resolve(writer.configuration()),
        ApprovalMode::Auto
    );
    assert_eq!(grants.grants().await.unwrap().len(), 1);
    assert_eq!(writer.configuration().resolved_text("approval.auto_study"), None);
}
