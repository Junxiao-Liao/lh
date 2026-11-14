#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use lh_core::{
    bootstrap,
    testing::configuration::{
        ConfigurationError, ScopeChoice, SubagentsDefaultModelKey, SubagentsGeneralEnabledKey,
        SubagentsMaxConcurrentKey, SubagentsModelsExploreKey, SubagentsModelsGeneralKey,
        WriteScope,
    },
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
            "lh-configuration-{}-{time}-{serial}",
            std::process::id()
        ));
        let root = base.join("project");
        let home = base.join("home");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&home).unwrap();
        ensure_state_tree(&root).unwrap();
        Self { root, home }
    }

    fn project_database(&self) -> bootstrap::ProjectDatabase {
        bootstrap::open_project_database(&self.root)
    }

    fn user_database(&self) -> bootstrap::UserDatabase {
        bootstrap::open_user_database(&self.home)
    }

    fn project_database_path(&self) -> PathBuf {
        self.root.join(".agents/config.db")
    }

    fn user_database_path(&self) -> PathBuf {
        self.home.join(".local/share/lh/config.db")
    }

    async fn open_editor(
        &self,
    ) -> Result<lh_core::testing::configuration::ConfigurationEditor, ConfigurationError> {
        bootstrap::open_interactive_configuration(self.project_database(), self.user_database())
            .await
    }

    async fn editor(&self) -> lh_core::testing::configuration::ConfigurationEditor {
        self.open_editor().await.unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(base) = self.root.parent() {
            let _ = fs::remove_dir_all(base);
        }
    }
}

fn clock(start: i64) -> impl FnMut() -> TimestampMs {
    let mut next = start;
    move || {
        next += 1;
        TimestampMs(next)
    }
}

#[tokio::test]
async fn defaults_apply_without_creating_a_database() {
    let fixture = Fixture::new();
    let editor = fixture.editor().await;
    let configuration = editor.configuration();

    assert_eq!(
        ApprovalModeKey::resolve(configuration),
        ApprovalMode::Manual
    );
    assert!(!SubagentsGeneralEnabledKey::resolve(configuration));
    assert_eq!(SubagentsMaxConcurrentKey::resolve(configuration).get(), 2);
    assert_eq!(
        SubagentsDefaultModelKey::resolve(configuration),
        None,
        "an unset model key must stay absent"
    );
    for name in [
        "approval.mode",
        "subagents.default_model",
        "subagents.models.explore",
        "subagents.models.general",
        "subagents.general.enabled",
        "subagents.max_concurrent",
    ] {
        assert_eq!(configuration.source(name), None, "{name} has a source");
    }
    assert_eq!(editor.scope(), None);
    assert!(!fixture.project_database_path().exists());
    assert!(!fixture.user_database_path().exists());
}

#[tokio::test]
async fn a_project_value_overrides_a_global_value() {
    let fixture = Fixture::new();
    let mut clock = clock(1);
    let mut editor = fixture.editor().await;

    editor
        .set("approval.mode", "auto", ScopeChoice::Global, clock())
        .await
        .unwrap();
    assert_eq!(
        ApprovalModeKey::resolve(editor.configuration()),
        ApprovalMode::Auto
    );
    assert_eq!(
        editor.configuration().source("approval.mode"),
        Some(WriteScope::Global)
    );

    editor
        .set(
            "approval.mode",
            "allow_edits",
            ScopeChoice::Project,
            clock(),
        )
        .await
        .unwrap();
    assert_eq!(
        ApprovalModeKey::resolve(editor.configuration()),
        ApprovalMode::AllowEdits
    );
    assert_eq!(
        editor.configuration().source("approval.mode"),
        Some(WriteScope::Project)
    );
    assert!(fixture.project_database_path().exists());
    assert!(fixture.user_database_path().exists());
}

#[tokio::test]
async fn a_global_value_overrides_the_built_in_default() {
    let fixture = Fixture::new();
    let mut editor = fixture.editor().await;

    editor
        .set(
            "subagents.max_concurrent",
            "5",
            ScopeChoice::Global,
            TimestampMs(1),
        )
        .await
        .unwrap();

    assert_eq!(
        SubagentsMaxConcurrentKey::resolve(editor.configuration()).get(),
        5
    );
    assert_eq!(
        editor.configuration().source("subagents.max_concurrent"),
        Some(WriteScope::Global)
    );
    assert!(!fixture.project_database_path().exists());
}

#[tokio::test]
async fn the_scope_choice_is_remembered_for_the_session() {
    let fixture = Fixture::new();
    let mut clock = clock(1);
    let mut editor = fixture.editor().await;

    editor
        .set("approval.mode", "auto", ScopeChoice::Project, clock())
        .await
        .unwrap();
    assert_eq!(editor.scope(), Some(WriteScope::Project));

    editor
        .set(
            "subagents.max_concurrent",
            "4",
            ScopeChoice::Remembered,
            clock(),
        )
        .await
        .unwrap();
    assert_eq!(
        SubagentsMaxConcurrentKey::resolve(editor.configuration()).get(),
        4
    );
    assert_eq!(
        editor.configuration().source("subagents.max_concurrent"),
        Some(WriteScope::Project)
    );

    let mut fresh = fixture.editor().await;
    let error = fresh
        .set(
            "approval.mode",
            "manual",
            ScopeChoice::Remembered,
            TimestampMs(9),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ConfigurationError::ScopeRequired));
}

#[tokio::test]
async fn a_reset_removes_the_row_and_falls_back_to_the_outer_scope() {
    let fixture = Fixture::new();
    let mut clock = clock(1);
    let mut editor = fixture.editor().await;

    editor
        .set("approval.mode", "auto", ScopeChoice::Global, clock())
        .await
        .unwrap();
    editor
        .set(
            "approval.mode",
            "allow_edits",
            ScopeChoice::Project,
            clock(),
        )
        .await
        .unwrap();

    editor
        .reset("approval.mode", ScopeChoice::Project)
        .await
        .unwrap();
    assert_eq!(
        ApprovalModeKey::resolve(editor.configuration()),
        ApprovalMode::Auto
    );
    assert_eq!(
        editor.configuration().source("approval.mode"),
        Some(WriteScope::Global)
    );

    editor
        .reset("approval.mode", ScopeChoice::Global)
        .await
        .unwrap();
    assert_eq!(
        ApprovalModeKey::resolve(editor.configuration()),
        ApprovalMode::Manual
    );
    assert_eq!(editor.configuration().source("approval.mode"), None);
}

#[tokio::test]
async fn an_invalid_value_is_refused_before_any_write() {
    let fixture = Fixture::new();
    let mut editor = fixture.editor().await;

    for (key, text) in [
        ("approval.mode", "turbo"),
        ("subagents.max_concurrent", "0"),
        ("subagents.default_model", "claude"),
        ("subagents.general.enabled", "yes"),
    ] {
        let error = editor
            .set(key, text, ScopeChoice::Project, TimestampMs(1))
            .await
            .unwrap_err();
        assert!(
            matches!(error, ConfigurationError::InvalidValue { .. }),
            "{key} accepted {text:?}"
        );
    }
    assert!(!fixture.project_database_path().exists());
    assert_eq!(editor.scope(), None);
}

#[tokio::test]
async fn an_unknown_key_is_refused() {
    let fixture = Fixture::new();
    let mut editor = fixture.editor().await;

    let error = editor
        .set(
            "approval.timeout",
            "5",
            ScopeChoice::Project,
            TimestampMs(1),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ConfigurationError::UnknownKey { .. }));
    let error = editor
        .reset("approval.timeout", ScopeChoice::Project)
        .await
        .unwrap_err();
    assert!(matches!(error, ConfigurationError::UnknownKey { .. }));
}

#[tokio::test]
async fn a_model_reference_round_trips() {
    let fixture = Fixture::new();
    let mut clock = clock(1);
    let mut editor = fixture.editor().await;

    editor
        .set(
            "subagents.default_model",
            "openrouter/anthropic/claude-sonnet-4",
            ScopeChoice::Project,
            clock(),
        )
        .await
        .unwrap();
    editor
        .set(
            "subagents.models.explore",
            "openrouter/moonshot/kimi",
            ScopeChoice::Remembered,
            clock(),
        )
        .await
        .unwrap();

    let configuration = editor.configuration();
    let default_model = SubagentsDefaultModelKey::resolve(configuration);
    assert_eq!(
        default_model.as_ref().map(|reference| reference.as_str()),
        Some("openrouter/anthropic/claude-sonnet-4")
    );
    let explore_model = SubagentsModelsExploreKey::resolve(configuration);
    assert_eq!(
        explore_model.as_ref().map(|reference| reference.as_str()),
        Some("openrouter/moonshot/kimi")
    );
    assert_eq!(SubagentsModelsGeneralKey::resolve(configuration), None);
}

#[tokio::test]
async fn a_corrupt_stored_row_fails_by_scope_and_key() {
    let fixture = Fixture::new();
    let mut editor = fixture.editor().await;
    editor
        .set(
            "approval.mode",
            "auto",
            ScopeChoice::Project,
            TimestampMs(1),
        )
        .await
        .unwrap();

    let raw = turso::Builder::new_local(fixture.project_database_path().to_str().unwrap())
        .build()
        .await
        .unwrap()
        .connect()
        .unwrap();
    raw.execute(
        "UPDATE configuration SET value = 'turbo' WHERE key = 'approval.mode'",
        (),
    )
    .await
    .unwrap();
    drop(raw);

    let error = fixture
        .open_editor()
        .await
        .err()
        .expect("a corrupt row must fail the load");
    assert!(matches!(
        error,
        ConfigurationError::InvalidStoredValue {
            scope: WriteScope::Project,
            key,
        } if key == "approval.mode"
    ));
}

#[tokio::test]
async fn an_unknown_stored_key_fails_the_load() {
    let fixture = Fixture::new();
    let mut editor = fixture.editor().await;
    editor
        .set(
            "approval.mode",
            "auto",
            ScopeChoice::Project,
            TimestampMs(1),
        )
        .await
        .unwrap();

    let raw = turso::Builder::new_local(fixture.project_database_path().to_str().unwrap())
        .build()
        .await
        .unwrap()
        .connect()
        .unwrap();
    raw.execute(
        "INSERT INTO configuration (key, value, updated_at_ms) VALUES ('approval.timeout', '5', 1)",
        (),
    )
    .await
    .unwrap();
    drop(raw);

    let error = fixture
        .open_editor()
        .await
        .err()
        .expect("an unknown row must fail the load");
    assert!(matches!(
        error,
        ConfigurationError::UnknownStoredKey {
            scope: WriteScope::Project,
            ..
        }
    ));
}

#[tokio::test]
async fn the_project_database_holds_configuration_and_grants() {
    let fixture = Fixture::new();
    let project_database = fixture.project_database();
    let mut editor = bootstrap::open_interactive_configuration(
        project_database.clone(),
        fixture.user_database(),
    )
    .await
    .unwrap();
    editor
        .set(
            "approval.mode",
            "auto",
            ScopeChoice::Project,
            TimestampMs(1),
        )
        .await
        .unwrap();

    let grants = bootstrap::open_project_grants(project_database);
    let columns = GrantColumns::command("git", "status", "/work");
    grants.record(&columns, TimestampMs(2)).await.unwrap();

    assert_eq!(grants.grants().await.unwrap().len(), 1);
    assert_eq!(
        ApprovalModeKey::resolve(fixture.editor().await.configuration()),
        ApprovalMode::Auto
    );
}
