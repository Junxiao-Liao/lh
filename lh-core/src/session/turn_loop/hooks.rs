//! Fires extension lifecycle hooks over the loaded extensions. A hook observes
//! or constrains; a throwing or over-budget handler is reported and its
//! extension disabled for the session, and the turn survives. Hooks carry no
//! effect context, so an effect request from a hook fails closed. Hooks and
//! sandbox turn boundaries belong to the session that loaded the extensions
//! and owns the guest: a child shares both and fires neither.

use serde_json::{Value as Json, json};

use crate::{
    extensions::{
        LoadedExtension,
        capability::{HookKind, effect::EffectDispatcher},
        lua::RuntimeError,
    },
    session::turn_loop::engine::SessionEngine,
    session_debug_log::{DebugEventKind, SessionDebugLog},
    tools::ToolResult,
};

pub(super) async fn session_start(engine: &SessionEngine) {
    if engine.child_prompt.is_some() {
        return;
    }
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
        dispatch(extension, "session-start", payload, &engine.debug_log).await;
    }
}

pub(super) async fn turn_start(engine: &SessionEngine, turn_index: usize) {
    if engine.child_prompt.is_some() {
        return;
    }
    #[cfg(feature = "sandbox")]
    engine.sandbox.begin_turn().await;
    for extension in &engine.extensions.extensions {
        if !extension.hooks.contains(&HookKind::TurnStart) {
            continue;
        }
        let payload = turn_payload(engine, turn_index);
        dispatch(extension, "turn-start", payload, &engine.debug_log).await;
    }
}

pub(super) async fn turn_end(engine: &SessionEngine, turn_index: usize) {
    if engine.child_prompt.is_some() {
        return;
    }
    #[cfg(feature = "sandbox")]
    engine.sandbox.end_turn().await;
    for extension in &engine.extensions.extensions {
        if !extension.hooks.contains(&HookKind::TurnEnd) {
            continue;
        }
        let payload = turn_payload(engine, turn_index);
        dispatch(extension, "turn-end", payload, &engine.debug_log).await;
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
    if engine.child_prompt.is_some() {
        return None;
    }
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
        if let Some(Json::String(reason)) =
            dispatch(extension, "before-tool-call", payload, &engine.debug_log).await
        {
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
    if engine.child_prompt.is_some() {
        return;
    }
    for extension in &engine.extensions.extensions {
        if !extension.hooks.contains(&HookKind::AfterToolResult) {
            continue;
        }
        let payload = json!({
            "tool_name": tool_name,
            "outcome": format!("{:?}", result.execution_outcome).to_lowercase(),
        });
        dispatch(extension, "after-tool-result", payload, &engine.debug_log).await;
    }
}

/// An interrupt stops the guest and terminates background tasks and child
/// runs; the next turn or resume starts a fresh VM and reconciles their
/// records. A child interrupt stops its own tasks but never the shared guest.
pub(super) async fn interrupted(engine: &SessionEngine) {
    let now = crate::tools::tasks::current_timestamp();
    engine.tasks.terminate_all(now).await;
    if engine.child_prompt.is_some() {
        return;
    }
    #[cfg(feature = "sandbox")]
    engine.sandbox.stop().await;
    if let Some(children) = &engine.children {
        children.terminate_all(now).await;
    }
}

pub(super) async fn session_end(engine: &SessionEngine) {
    let now = crate::tools::tasks::current_timestamp();
    engine.tasks.terminate_all(now).await;
    if engine.child_prompt.is_some() {
        return;
    }
    #[cfg(feature = "sandbox")]
    engine.sandbox.stop().await;
    if let Some(children) = &engine.children {
        children.terminate_all(now).await;
    }
    for extension in &engine.extensions.extensions {
        if extension.hooks.contains(&HookKind::SessionEnd) {
            let payload = json!({"session_id": engine.session_id});
            dispatch(extension, "session-end", payload, &engine.debug_log).await;
        }
        extension.runtime.close().await;
    }
}

async fn dispatch(
    extension: &LoadedExtension,
    event: &str,
    payload: Json,
    debug_log: &SessionDebugLog,
) -> Option<Json> {
    let mut effects = EffectDispatcher::new(vec![], None);
    match extension
        .runtime
        .dispatch(event, payload, &mut effects)
        .await
    {
        Ok(value) => Some(value),
        Err(RuntimeError::Disabled) => None,
        Err(RuntimeError::Handler(message)) => {
            debug_log.record(
                crate::tools::tasks::current_timestamp(),
                DebugEventKind::Error {
                    operation: "extension_hook".to_owned(),
                    context: Some(format!("{}:{event}", extension.name)),
                    message: message.clone(),
                },
            );
            eprintln!("[extension] {} {event} failed: {message}", extension.name);
            None
        }
        Err(error) => {
            let message = error.to_string();
            debug_log.record(
                crate::tools::tasks::current_timestamp(),
                DebugEventKind::Error {
                    operation: "extension_hook".to_owned(),
                    context: Some(format!("{}:{event}", extension.name)),
                    message: message.clone(),
                },
            );
            eprintln!("[extension] {} {event} failed: {message}", extension.name);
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
