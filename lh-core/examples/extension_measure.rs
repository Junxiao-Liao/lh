#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs,
    sync::{Arc, atomic::AtomicBool},
    time::Instant,
};

use lh_core::{
    api::{
        extensions::{EffectHandler, FailClosedTrust},
        project_state::{ensure_state_tree, user_extensions_directory},
        storage::TimestampMs,
    },
    bootstrap,
};
use serde_json::{Value as Json, json};
use tokio_util::sync::CancellationToken;

const MANIFEST: &str =
    "name = \"bench\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"hook\"]\n";
const ENTRY: &str = r#"register_hook("turn-start", function(payload) end)"#;

struct NoEffects;

#[async_trait::async_trait]
impl EffectHandler for NoEffects {
    async fn handle(&mut self, primitive: &str, _arguments: &Json) -> Result<Json, String> {
        Err(format!("primitive {primitive} unavailable"))
    }
}

#[tokio::main]
async fn main() {
    let base = std::env::temp_dir().join(format!("lh-ext-measure-{}", std::process::id()));
    let root = base.join("project");
    let home = base.join("home");
    let extension = user_extensions_directory(&home).join("bench");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&extension).unwrap();
    fs::write(extension.join("extension.toml"), MANIFEST).unwrap();
    fs::write(extension.join("main.lua"), ENTRY).unwrap();
    ensure_state_tree(&root).unwrap();

    let project = bootstrap::open_project_database(&root);
    let user = bootstrap::open_user_database(&home);
    let interrupt = Arc::new(AtomicBool::new(false));

    let start = Instant::now();
    let first = bootstrap::load_extensions(bootstrap::LoadExtensionsRequest {
        workspace_root: &root,
        home: &home,
        project: &project,
        user: &user,
        explicit: &[],
        trust: &FailClosedTrust,
        interrupt: Arc::clone(&interrupt),
        now: TimestampMs(1),
    })
    .await;
    let first_load = start.elapsed();
    assert_eq!(first.extensions.len(), 1, "first load: {:?}", first.errors);

    let Some(first_ext) = first.extensions.first() else {
        return;
    };
    let runtime = Arc::clone(&first_ext.scripted.as_ref().unwrap().runtime);
    let start = Instant::now();
    let second = bootstrap::load_extensions(bootstrap::LoadExtensionsRequest {
        workspace_root: &root,
        home: &home,
        project: &project,
        user: &user,
        explicit: &[],
        trust: &FailClosedTrust,
        interrupt: Arc::clone(&interrupt),
        now: TimestampMs(1),
    })
    .await;
    let second_load = start.elapsed();
    assert_eq!(second.extensions.len(), 1);

    let payload = json!({});
    let cancel = CancellationToken::new();
    let iterations = 200u32;
    let start = Instant::now();
    for _ in 0..iterations {
        let mut effects = NoEffects;
        runtime
            .dispatch("turn-start", payload.clone(), &mut effects, &cancel)
            .await
            .unwrap();
    }
    let per_hook = start.elapsed() / iterations;

    use std::io::Write;
    let mut stdout = std::io::stdout().lock();
    let _ = writeln!(
        stdout,
        "machine={} os={}",
        std::env::consts::ARCH,
        std::env::consts::OS
    );
    let _ = writeln!(
        stdout,
        "first_load_ms={:.3}",
        first_load.as_secs_f64() * 1000.0
    );
    let _ = writeln!(
        stdout,
        "second_load_ms={:.3}",
        second_load.as_secs_f64() * 1000.0
    );
    let _ = writeln!(
        stdout,
        "per_hook_dispatch_us={:.3}",
        per_hook.as_secs_f64() * 1_000_000.0
    );
    let _ = writeln!(stdout, "hook_iterations={iterations}");

    for extension in &first.extensions {
        if let Some(scripted) = &extension.scripted {
            scripted.runtime.close().await;
        }
    }
    for extension in &second.extensions {
        if let Some(scripted) = &extension.scripted {
            scripted.runtime.close().await;
        }
    }
    let _ = fs::remove_dir_all(&base);
}
