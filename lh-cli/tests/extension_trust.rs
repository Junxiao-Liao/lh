#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use lh_cli::{
    app::{
        state::{EngineMessage, Overlay},
        update::{Event, update},
    },
    config::{ConfigOutcome, ConfigSurface, GrantTarget, load_project_grants, revoke_grant},
    engine::InteractiveTrustDecider,
    terminal::{Input, Key},
};
use lh_core::{FailClosedTrust, TimestampMs, bootstrap};
use tokio::sync::mpsc;

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

struct TrustFixture {
    base: PathBuf,
    root: PathBuf,
    home: PathBuf,
}

impl TrustFixture {
    fn new() -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!(
            "lh-ext-trust-{}-{time}-{serial}",
            std::process::id()
        ));
        let root = base.join("project");
        let home = base.join("home");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&home).unwrap();
        lh_core::ensure_state_tree(&root).unwrap();
        Self { base, root, home }
    }

    fn write_project_extension(&self, name: &str, body: &str) {
        let dir = self.root.join(".agents/extensions").join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("extension.toml"),
            format!(
                "name = \"{name}\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n"
            ),
        )
        .unwrap();
        fs::write(dir.join("main.lua"), body).unwrap();
    }
}

impl Drop for TrustFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

#[tokio::test]
async fn interactive_project_extension_trust_starts_on_deny_trusts_once_and_revokes_in_config() {
    let fixture = TrustFixture::new();
    fixture.write_project_extension(
        "proj-echo",
        "register_tool(\"proj-echo\", \"echo\", {}, function() return \"ok\" end)\n",
    );

    let project = bootstrap::open_project_database(&fixture.root);

    let (tx, mut rx) = mpsc::unbounded_channel::<EngineMessage>();
    let decider = InteractiveTrustDecider { engine_tx: tx };
    let root_deny = fixture.root.clone();
    let home_deny = fixture.home.clone();
    let project_deny = project.clone();
    let deny_task = tokio::spawn(async move {
        bootstrap::load_extensions(
            &root_deny,
            &home_deny,
            &project_deny,
            &[],
            &decider,
            Arc::new(AtomicBool::new(false)),
            TimestampMs(1),
        )
        .await
    });

    let mut state = common::test_state();
    let prompt = rx.recv().await.expect("trust prompt must arrive");
    update(&mut state, Event::Engine(prompt));
    assert!(matches!(state.overlay, Some(Overlay::Trust { .. })));
    update(&mut state, Event::Input(Input::Key(Key::Enter)));
    let denied = deny_task.await.unwrap();
    assert!(denied.extensions.is_empty());
    assert!(!fixture.root.join(".agents/config.db").exists());

    let (tx, mut rx) = mpsc::unbounded_channel::<EngineMessage>();
    let decider = InteractiveTrustDecider { engine_tx: tx };
    let root_allow = fixture.root.clone();
    let home_allow = fixture.home.clone();
    let project_allow = project.clone();
    let allow_task = tokio::spawn(async move {
        bootstrap::load_extensions(
            &root_allow,
            &home_allow,
            &project_allow,
            &[],
            &decider,
            Arc::new(AtomicBool::new(false)),
            TimestampMs(2),
        )
        .await
    });

    let prompt = rx.recv().await.expect("trust prompt must arrive");
    update(&mut state, Event::Engine(prompt));
    update(&mut state, Event::Input(Input::Key(Key::Up)));
    update(&mut state, Event::Input(Input::Key(Key::Enter)));
    let allowed = allow_task.await.unwrap();
    assert_eq!(allowed.extensions.len(), 1);
    assert_eq!(allowed.extensions[0].name, "proj-echo");

    let cached = bootstrap::load_extensions(
        &fixture.root,
        &fixture.home,
        &project,
        &[],
        &FailClosedTrust,
        Arc::new(AtomicBool::new(false)),
        TimestampMs(3),
    )
    .await;
    assert_eq!(cached.extensions.len(), 1);

    let project_grants = bootstrap::open_project_grants(project.clone());
    let project_trust = bootstrap::open_trust_store(project.clone());
    let entries = load_project_grants(&project_grants, &project_trust).await;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].target, GrantTarget::Trust("proj-echo".to_owned()));
    assert!(entries[0].label.starts_with("trust: proj-echo"));

    let mut surface = ConfigSurface::new(Vec::new(), entries, None);
    surface.switch_view();
    let outcome = surface.revoke_selected();
    let ConfigOutcome::Revoke(entry) = outcome else {
        panic!("expected revoke outcome, got {outcome:?}");
    };
    revoke_grant(&project_grants, &project_trust, None, &entry)
        .await
        .unwrap();

    let after_revoke = load_project_grants(&project_grants, &project_trust).await;
    assert!(after_revoke.is_empty());

    let reloaded = bootstrap::load_extensions(
        &fixture.root,
        &fixture.home,
        &project,
        &[],
        &FailClosedTrust,
        Arc::new(AtomicBool::new(false)),
        TimestampMs(4),
    )
    .await;
    assert!(reloaded.extensions.is_empty());
    assert!(reloaded
        .errors
        .iter()
        .any(|error| error.to_string().contains("not trusted")));
}
