#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use lh_core::testing::agents::keys::{
    SubagentsDefaultModelKey, SubagentsGeneralEnabledKey, SubagentsMaxConcurrentKey,
    SubagentsModelsExploreKey, SubagentsModelsGeneralKey,
};
use lh_core::{
    bootstrap,
    testing::configuration::{
        ConfigurationError, ConfigurationWriter, WriteScope,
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

    async fn open_writer(&self) -> Result<ConfigurationWriter, ConfigurationError> {
        bootstrap::open_configuration_writer(
            self.project_database(),
            self.user_database(),
            Vec::new(),
        )
        .await
    }

    async fn writer(&self) -> ConfigurationWriter {
        self.open_writer().await.unwrap()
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
    let writer = fixture.writer().await;
    let configuration = writer.configuration();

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
    assert!(!fixture.project_database_path().exists());
    assert!(!fixture.user_database_path().exists());
}

#[tokio::test]
async fn a_project_value_overrides_a_global_value() {
    let fixture = Fixture::new();
    let mut clock = clock(1);
    let mut writer = fixture.writer().await;

    writer
        .set("approval.mode", "auto", WriteScope::Global, clock())
        .await
        .unwrap();
    assert_eq!(
        ApprovalModeKey::resolve(writer.configuration()),
        ApprovalMode::Auto
    );
    assert_eq!(
        writer.configuration().source("approval.mode"),
        Some(WriteScope::Global)
    );

    writer
        .set("approval.mode", "allow_edits", WriteScope::Project, clock())
        .await
        .unwrap();
    assert_eq!(
        ApprovalModeKey::resolve(writer.configuration()),
        ApprovalMode::AllowEdits
    );
    assert_eq!(
        writer.configuration().source("approval.mode"),
        Some(WriteScope::Project)
    );
    assert!(fixture.project_database_path().exists());
    assert!(fixture.user_database_path().exists());
}

#[tokio::test]
async fn a_global_value_overrides_the_built_in_default() {
    let fixture = Fixture::new();
    let mut writer = fixture.writer().await;

    writer
        .set(
            "subagents.max_concurrent",
            "5",
            WriteScope::Global,
            TimestampMs(1),
        )
        .await
        .unwrap();

    assert_eq!(
        SubagentsMaxConcurrentKey::resolve(writer.configuration()).get(),
        5
    );
    assert_eq!(
        writer.configuration().source("subagents.max_concurrent"),
        Some(WriteScope::Global)
    );
    assert!(!fixture.project_database_path().exists());
}

#[tokio::test]
async fn a_reset_removes_the_row_and_falls_back_to_the_outer_scope() {
    let fixture = Fixture::new();
    let mut clock = clock(1);
    let mut writer = fixture.writer().await;

    writer
        .set("approval.mode", "auto", WriteScope::Global, clock())
        .await
        .unwrap();
    writer
        .set("approval.mode", "allow_edits", WriteScope::Project, clock())
        .await
        .unwrap();

    writer
        .reset("approval.mode", WriteScope::Project)
        .await
        .unwrap();
    assert_eq!(
        ApprovalModeKey::resolve(writer.configuration()),
        ApprovalMode::Auto
    );
    assert_eq!(
        writer.configuration().source("approval.mode"),
        Some(WriteScope::Global)
    );

    writer
        .reset("approval.mode", WriteScope::Global)
        .await
        .unwrap();
    assert_eq!(
        ApprovalModeKey::resolve(writer.configuration()),
        ApprovalMode::Manual
    );
    assert_eq!(writer.configuration().source("approval.mode"), None);
}

#[tokio::test]
async fn an_invalid_value_is_refused_before_any_write() {
    let fixture = Fixture::new();
    let mut writer = fixture.writer().await;

    for (key, text) in [
        ("approval.mode", "turbo"),
        ("subagents.max_concurrent", "0"),
        ("subagents.default_model", "claude"),
        ("subagents.general.enabled", "yes"),
    ] {
        let error = writer
            .set(key, text, WriteScope::Project, TimestampMs(1))
            .await
            .unwrap_err();
        assert!(
            matches!(error, ConfigurationError::InvalidValue { .. }),
            "{key} accepted {text:?}"
        );
    }
    assert!(!fixture.project_database_path().exists());
}

#[tokio::test]
async fn an_unknown_key_is_refused() {
    let fixture = Fixture::new();
    let mut writer = fixture.writer().await;

    for key in ["approval.timeout", "approval.auto_study"] {
        let error = writer
            .set(key, "5", WriteScope::Project, TimestampMs(1))
            .await
            .unwrap_err();
        assert!(matches!(error, ConfigurationError::UnknownKey { .. }), "{key}");
        let error = writer
            .reset(key, WriteScope::Project)
            .await
            .unwrap_err();
        assert!(matches!(error, ConfigurationError::UnknownKey { .. }), "{key}");
    }
}

#[tokio::test]
async fn a_model_reference_round_trips() {
    let fixture = Fixture::new();
    let mut clock = clock(1);
    let mut writer = fixture.writer().await;

    writer
        .set(
            "subagents.default_model",
            "openrouter/anthropic/claude-sonnet-4",
            WriteScope::Project,
            clock(),
        )
        .await
        .unwrap();
    writer
        .set(
            "subagents.models.explore",
            "openrouter/moonshot/kimi",
            WriteScope::Project,
            clock(),
        )
        .await
        .unwrap();

    let configuration = writer.configuration();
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
    let mut writer = fixture.writer().await;
    writer
        .set("approval.mode", "auto", WriteScope::Project, TimestampMs(1))
        .await
        .unwrap();

    let raw = turso::Builder::new_local(fixture.project_database_path().to_str().unwrap())
        .build()
        .await
        .unwrap();
    let raw = raw.connect().unwrap();
    raw.execute(
        "UPDATE configuration SET value = 'turbo' WHERE key = 'approval.mode'",
        (),
    )
    .await
    .unwrap();
    drop(raw);

    let error = fixture
        .open_writer()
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
    let mut writer = fixture.writer().await;
    writer
        .set("approval.mode", "auto", WriteScope::Project, TimestampMs(1))
        .await
        .unwrap();

    let raw = turso::Builder::new_local(fixture.project_database_path().to_str().unwrap())
        .build()
        .await
        .unwrap();
    let raw = raw.connect().unwrap();
    raw.execute(
        "INSERT INTO configuration (key, value, updated_at_ms) VALUES ('approval.timeout', '5', 1)",
        (),
    )
    .await
    .unwrap();
    drop(raw);

    let error = fixture
        .open_writer()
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
    let mut writer = bootstrap::open_configuration_writer(
        project_database.clone(),
        fixture.user_database(),
        Vec::new(),
    )
    .await
    .unwrap();
    writer
        .set("approval.mode", "auto", WriteScope::Project, TimestampMs(1))
        .await
        .unwrap();

    let grants = bootstrap::open_project_grants(project_database);
    let columns = GrantColumns::command("git", "status", "/work");
    grants.record(&columns, TimestampMs(2)).await.unwrap();

    assert_eq!(grants.grants().await.unwrap().len(), 1);
    assert_eq!(
        ApprovalModeKey::resolve(fixture.writer().await.configuration()),
        ApprovalMode::Auto
    );
}
#[tokio::test]
async fn a_key_family_round_trips_per_field_with_scope_precedence() {
    let fixture = Fixture::new();
    let mut writer = fixture.writer().await;
    writer
        .set("subagents.backend", "codex", WriteScope::Global, TimestampMs(1))
        .await
        .unwrap();
    writer
        .set("workflows.backend", "claude", WriteScope::Project, TimestampMs(1))
        .await
        .unwrap();
    writer
        .set(
            "subagents.external.codex.command",
            "global-codex",
            WriteScope::Global,
            TimestampMs(1),
        )
        .await
        .unwrap();
    writer
        .set(
            "subagents.external.codex.args",
            r#"["--acp"]"#,
            WriteScope::Global,
            TimestampMs(1),
        )
        .await
        .unwrap();
    writer
        .set(
            "subagents.external.codex.command",
            "project-codex",
            WriteScope::Project,
            TimestampMs(2),
        )
        .await
        .unwrap();
    let configuration = writer.configuration();
    assert_eq!(
        configuration.resolved_text("subagents.backend"),
        Some("codex")
    );
    assert_eq!(
        configuration.resolved_text("workflows.backend"),
        Some("claude")
    );
    assert_eq!(
        configuration.source("workflows.backend"),
        Some(WriteScope::Project)
    );
    assert_eq!(
        configuration.resolved_text("subagents.external.codex.command"),
        Some("project-codex")
    );
    assert_eq!(
        configuration.source("subagents.external.codex.command"),
        Some(WriteScope::Project)
    );
    assert_eq!(
        configuration.resolved_text("subagents.external.codex.args"),
        Some(r#"["--acp"]"#)
    );
    assert_eq!(
        configuration.source("subagents.external.codex.args"),
        Some(WriteScope::Global)
    );
    let listed = configuration.resolved_under("subagents.external.");
    assert_eq!(listed.len(), 2);
    let entries = lh_core::testing::agents::external::external_entries(configuration);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].command, "project-codex");
    assert_eq!(entries[0].args, vec!["--acp".to_owned()]);
    writer
        .reset("subagents.external.codex.command", WriteScope::Project)
        .await
        .unwrap();
    assert_eq!(
        writer
            .configuration()
            .resolved_text("subagents.external.codex.command"),
        Some("global-codex"),
        "a reset falls back to the outer scope per full key"
    );
}

#[tokio::test]
async fn malformed_or_invalid_family_keys_are_refused() {
    let fixture = Fixture::new();
    let mut writer = fixture.writer().await;
    for key in [
        "subagents.external.lh.command",
        "subagents.external.codex",
        "subagents.external..command",
        "subagents.external.a.b.command",
        "subagents.external.a b.command",
        "subagents.external.codex.unknown",
    ] {
        let error = writer
            .set(key, "x", WriteScope::Project, TimestampMs(1))
            .await
            .unwrap_err();
        assert!(matches!(error, ConfigurationError::UnknownKey { .. }), "{key}");
    }
    let error = writer
        .set(
            "subagents.external.codex.args",
            "--acp",
            WriteScope::Project,
            TimestampMs(1),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ConfigurationError::InvalidValue { .. }));
    let error = writer
        .set(
            "subagents.external.codex.env",
            r#"{"KEY":1}"#,
            WriteScope::Project,
            TimestampMs(1),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ConfigurationError::InvalidValue { .. }));
    let error = writer
        .set(
            "subagents.external.codex.command",
            "   ",
            WriteScope::Project,
            TimestampMs(1),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ConfigurationError::InvalidValue { .. }));
    for (key, value) in [
        ("subagents.backend", ""),
        ("subagents.backend", "bad.name"),
        ("subagents.backend", "bad name"),
        ("workflows.backend", ""),
        ("workflows.backend", "bad.name"),
    ] {
        let error = writer
            .set(key, value, WriteScope::Project, TimestampMs(1))
            .await
            .unwrap_err();
        assert!(matches!(error, ConfigurationError::InvalidValue { .. }), "{key}={value:?}");
    }
    assert!(!fixture.project_database_path().exists());
}
