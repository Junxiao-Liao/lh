//! Fires extension lifecycle hooks over the loaded extensions. A hook observes
//! or constrains; a throwing or over-budget handler is reported and its
//! extension disabled for the session, and the turn survives. Hooks carry no
//! effect context, so an effect request from a hook fails closed.

use crate::{
    extensions::{
        LoadedExtension,
        capability::{HookKind, effect::EffectDispatcher},
        scheme::{RuntimeError, sexpr::Sexpr},
    },
    project_state::extension_cache_directory,
    session::turn_loop::engine::SessionEngine,
    tools::ToolResult,
};

pub(super) async fn session_start(engine: &SessionEngine) {
    if engine
        .session_started
        .swap(true, std::sync::atomic::Ordering::SeqCst)
    {
        return;
    }
    for extension in &engine.extensions.extensions {
        if !extension.hooks.contains(&HookKind::SessionStart) {
            continue;
        }
        let payload = Sexpr::List(vec![
            pair("session-id", &engine.session_id),
            pair(
                "workspace-root",
                &engine.workspace_root.display().to_string(),
            ),
            pair(
                "cache-path",
                &extension_cache_directory(&engine.workspace_root, &extension.name)
                    .display()
                    .to_string(),
            ),
        ]);
        dispatch(extension, "session-start", payload).await;
    }
}

pub(super) async fn turn_start(engine: &SessionEngine, turn_index: usize) {
    #[cfg(feature = "sandbox")]
    engine.sandbox.begin_turn().await;
    for extension in &engine.extensions.extensions {
        if !extension.hooks.contains(&HookKind::TurnStart) {
            continue;
        }
        let payload = Sexpr::List(vec![
            pair("session-id", &engine.session_id),
            Sexpr::List(vec![
                Sexpr::symbol("turn-index"),
                Sexpr::Integer(turn_index as i64),
            ]),
        ]);
        dispatch(extension, "turn-start", payload).await;
    }
}

pub(super) async fn turn_end(engine: &SessionEngine, turn_index: usize) {
    #[cfg(feature = "sandbox")]
    engine.sandbox.end_turn().await;
    for extension in &engine.extensions.extensions {
        if !extension.hooks.contains(&HookKind::TurnEnd) {
            continue;
        }
        let payload = Sexpr::List(vec![
            pair("session-id", &engine.session_id),
            Sexpr::List(vec![
                Sexpr::symbol("turn-index"),
                Sexpr::Integer(turn_index as i64),
            ]),
        ]);
        dispatch(extension, "turn-end", payload).await;
    }
}

/// Returns a denial reason when a `before_tool_call` hook restricts the call.
/// A hook can only deny; it can never allow a mutation.
pub(super) async fn before_tool_call(
    engine: &SessionEngine,
    tool_name: &str,
    arguments: &str,
) -> Option<String> {
    let arguments = serde_json::from_str(arguments).unwrap_or(serde_json::Value::Null);
    for extension in &engine.extensions.extensions {
        if !extension.hooks.contains(&HookKind::BeforeToolCall) {
            continue;
        }
        let payload = Sexpr::List(vec![
            pair("tool-name", tool_name),
            Sexpr::List(vec![
                Sexpr::symbol("arguments"),
                crate::extensions::scheme::sexpr::from_json(&arguments),
            ]),
            pair("mode", "manual"),
        ]);
        if let Some(value) = dispatch(extension, "before-tool-call", payload).await {
            let items = value.as_list().unwrap_or(&[]);
            if items.first().and_then(Sexpr::as_symbol) == Some("deny") {
                let reason = items
                    .get(1)
                    .and_then(Sexpr::as_str)
                    .unwrap_or("denied by extension hook")
                    .to_owned();
                return Some(reason);
            }
        }
    }
    None
}

pub(super) async fn after_tool_result(
    engine: &SessionEngine,
    tool_name: &str,
    result: &ToolResult,
) {
    for extension in &engine.extensions.extensions {
        if !extension.hooks.contains(&HookKind::AfterToolResult) {
            continue;
        }
        let payload = Sexpr::List(vec![
            pair("tool-name", tool_name),
            Sexpr::List(vec![
                Sexpr::symbol("outcome"),
                Sexpr::symbol(&format!("{:?}", result.execution_outcome).to_lowercase()),
            ]),
        ]);
        dispatch(extension, "after-tool-result", payload).await;
    }
}

/// An interrupt stops the guest and terminates background tasks; the next
/// turn or resume starts a fresh VM and reconciles their records.
pub(super) async fn interrupted(engine: &SessionEngine) {
    engine
        .tasks
        .terminate_all(crate::tools::tasks::current_timestamp())
        .await;
    #[cfg(feature = "sandbox")]
    engine.sandbox.stop().await;
    #[cfg(not(feature = "sandbox"))]
    let _ = engine;
}

pub(super) async fn session_end(engine: &SessionEngine) {
    engine
        .tasks
        .terminate_all(crate::tools::tasks::current_timestamp())
        .await;
    #[cfg(feature = "sandbox")]
    engine.sandbox.stop().await;
    for extension in &engine.extensions.extensions {
        if extension.hooks.contains(&HookKind::SessionEnd) {
            let payload = Sexpr::List(vec![pair("session-id", &engine.session_id)]);
            dispatch(extension, "session-end", payload).await;
        }
        extension.runtime.close();
    }
}

async fn dispatch(extension: &LoadedExtension, event: &str, payload: Sexpr) -> Option<Sexpr> {
    let mut effects = EffectDispatcher::new(vec![], None);
    match extension
        .runtime
        .dispatch(event, payload, &mut effects)
        .await
    {
        Ok(value) => Some(value),
        Err(RuntimeError::Disabled) => None,
        Err(error) => {
            eprintln!("[extension] {} {event} failed: {error}", extension.name);
            extension.runtime.close();
            None
        }
    }
}

fn pair(key: &str, value: &str) -> Sexpr {
    Sexpr::List(vec![Sexpr::symbol(key), Sexpr::string(value)])
}
