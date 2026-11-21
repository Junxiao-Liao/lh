//! Fires extension lifecycle hooks over the loaded extensions. A hook observes
//! or constrains; a throwing or over-budget handler is reported and its
//! extension disabled for the session, and the turn survives. Hooks carry no
//! effect context, so an effect request from a hook fails closed.

use serde_json::{Value as Json, json};

use crate::{
    extensions::{
        LoadedExtension,
        capability::{HookKind, effect::EffectDispatcher},
        lua::RuntimeError,
    },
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
        let payload = json!({
            "session_id": engine.session_id,
            "workspace_root": engine.workspace_root.display().to_string(),
        });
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
        let payload = turn_payload(engine, turn_index);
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
        let payload = turn_payload(engine, turn_index);
        dispatch(extension, "turn-end", payload).await;
    }
}

/// Returns a denial reason when a `before_tool_call` hook restricts the call.
/// A hook can only deny; it can never allow a mutation. A string return value
/// is the denial reason; nil or true allows.
pub(super) async fn before_tool_call(
    engine: &SessionEngine,
    tool_name: &str,
    arguments: &str,
) -> Option<String> {
    let arguments = serde_json::from_str(arguments).unwrap_or(Json::Null);
    for extension in &engine.extensions.extensions {
        if !extension.hooks.contains(&HookKind::BeforeToolCall) {
            continue;
        }
        let payload = json!({
            "tool_name": tool_name,
            "arguments": arguments,
            "mode": engine.approval.mode().as_str(),
        });
        if let Some(Json::String(reason)) = dispatch(extension, "before-tool-call", payload).await {
            return Some(reason);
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
        let payload = json!({
            "tool_name": tool_name,
            "outcome": format!("{:?}", result.execution_outcome).to_lowercase(),
        });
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
            let payload = json!({"session_id": engine.session_id});
            dispatch(extension, "session-end", payload).await;
        }
        extension.runtime.close().await;
    }
}

async fn dispatch(extension: &LoadedExtension, event: &str, payload: Json) -> Option<Json> {
    let mut effects = EffectDispatcher::new(vec![], None);
    match extension
        .runtime
        .dispatch(event, payload, &mut effects)
        .await
    {
        Ok(value) => Some(value),
        Err(RuntimeError::Disabled) => None,
        Err(RuntimeError::Handler(message)) => {
            eprintln!("[extension] {} {event} failed: {message}", extension.name);
            None
        }
        Err(error) => {
            eprintln!("[extension] {} {event} failed: {error}", extension.name);
            extension.runtime.close().await;
            None
        }
    }
}

fn turn_payload(engine: &SessionEngine, turn_index: usize) -> Json {
    json!({
        "session_id": engine.session_id,
        "turn_index": turn_index,
    })
}
