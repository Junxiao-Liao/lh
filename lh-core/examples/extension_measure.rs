//! Records extension resource samples: first-load time, second-load time and
//! per-hook dispatch latency. Run with
//! `cargo run -p lh-core --example extension_measure --release`. Binary size is
//! measured from the built example binary; these samples are machine-tagged and
//! not a cross-machine baseline.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs,
    sync::{Arc, atomic::AtomicBool},
    time::Instant,
};

use lh_core::{
    FailClosedTrust, TimestampMs, bootstrap,
    testing::extensions::lua::EffectHandler,
};
use serde_json::{Value as Json, json};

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
    let extension = home.join(".local/share/lh/extensions/bench");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&extension).unwrap();
    fs::write(extension.join("extension.toml"), MANIFEST).unwrap();
    fs::write(extension.join("main.lua"), ENTRY).unwrap();
    lh_core::testing::project_state::ensure_state_tree(&root).unwrap();

    let project = bootstrap::open_project_database(&root);
    let interrupt = Arc::new(AtomicBool::new(false));

    let start = Instant::now();
    let first = bootstrap::load_extensions(
        &root,
        &home,
        &project,
        &[],
        &FailClosedTrust,
        Arc::clone(&interrupt),
        TimestampMs(1),
    )
    .await;
    let first_load = start.elapsed();
    assert_eq!(first.extensions.len(), 1, "first load: {:?}", first.errors);

    let runtime = Arc::clone(&first.extensions[0].runtime);
    let start = Instant::now();
    let second = bootstrap::load_extensions(
        &root,
        &home,
        &project,
        &[],
        &FailClosedTrust,
        Arc::clone(&interrupt),
        TimestampMs(1),
    )
    .await;
    let second_load = start.elapsed();
    assert_eq!(second.extensions.len(), 1);

    let payload = json!({});
    let iterations = 200u32;
    let start = Instant::now();
    for _ in 0..iterations {
        let mut effects = NoEffects;
        runtime
            .dispatch("turn-start", payload.clone(), &mut effects)
            .await
            .unwrap();
    }
    let per_hook = start.elapsed() / iterations;

    println!(
        "machine={} os={}",
        std::env::consts::ARCH,
        std::env::consts::OS
    );
    println!(
        "first_load_ms={:.3}",
        first_load.as_secs_f64() * 1000.0
    );
    println!("second_load_ms={:.3}", second_load.as_secs_f64() * 1000.0);
    println!(
        "per_hook_dispatch_us={:.3}",
        per_hook.as_secs_f64() * 1_000_000.0
    );
    println!("hook_iterations={iterations}");

    for extension in &first.extensions {
        extension.runtime.close().await;
    }
    for extension in &second.extensions {
        extension.runtime.close().await;
    }
    let _ = fs::remove_dir_all(&base);
}