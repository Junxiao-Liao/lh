use serde_json::{Value as Json, json};

use crate::{
    extensions::{
        ScriptedExtension,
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
        let Some(scripted) = &extension.scripted else {
            continue;
        };
        if !scripted.hooks.contains(&HookKind::SessionStart) {
            continue;
        }
        let payload = json!({
            "session_id": engine.session_id,
            "workspace_root": engine.workspace_root.display().to_string(),
        });
        dispatch(
            &extension.name,
            scripted,
            "session-start",
            payload,
            &engine.debug_log,
        )
        .await;
    }
}

pub(super) async fn turn_start(engine: &SessionEngine, turn_index: usize) {
    if engine.child_prompt.is_some() {
        return;
    }
    #[cfg(feature = "sandbox")]
    engine.sandbox.begin_turn().await;
    for extension in &engine.extensions.extensions {
        let Some(scripted) = &extension.scripted else {
            continue;
        };
        if !scripted.hooks.contains(&HookKind::TurnStart) {
            continue;
        }
        let payload = turn_payload(engine, turn_index);
        dispatch(
            &extension.name,
            scripted,
            "turn-start",
            payload,
            &engine.debug_log,
        )
        .await;
    }
}

pub(super) async fn turn_end(engine: &SessionEngine, turn_index: usize) {
    if engine.child_prompt.is_some() {
        return;
    }
    #[cfg(feature = "sandbox")]
    engine.sandbox.end_turn().await;
    for extension in &engine.extensions.extensions {
        let Some(scripted) = &extension.scripted else {
            continue;
        };
        if !scripted.hooks.contains(&HookKind::TurnEnd) {
            continue;
        }
        let payload = turn_payload(engine, turn_index);
        dispatch(
            &extension.name,
            scripted,
            "turn-end",
            payload,
            &engine.debug_log,
        )
        .await;
    }
}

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
        let Some(scripted) = &extension.scripted else {
            continue;
        };
        if !scripted.hooks.contains(&HookKind::BeforeToolCall) {
            continue;
        }
        let payload = json!({
            "tool_name": tool_name,
            "arguments": arguments,
            "mode": engine.approval.mode().as_str(),
        });
        if let Some(Json::String(reason)) = dispatch(
            &extension.name,
            scripted,
            "before-tool-call",
            payload,
            &engine.debug_log,
        )
        .await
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
        let Some(scripted) = &extension.scripted else {
            continue;
        };
        if !scripted.hooks.contains(&HookKind::AfterToolResult) {
            continue;
        }
        let payload = json!({
            "tool_name": tool_name,
            "outcome": format!("{:?}", result.execution_outcome).to_lowercase(),
        });
        dispatch(
            &extension.name,
            scripted,
            "after-tool-result",
            payload,
            &engine.debug_log,
        )
        .await;
    }
}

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
        let Some(scripted) = &extension.scripted else {
            continue;
        };
        if scripted.hooks.contains(&HookKind::SessionEnd) {
            let payload = json!({"session_id": engine.session_id});
            dispatch(
                &extension.name,
                scripted,
                "session-end",
                payload,
                &engine.debug_log,
            )
            .await;
        }
        scripted.runtime.close().await;
    }
}

async fn dispatch(
    extension_name: &str,
    scripted: &ScriptedExtension,
    event: &str,
    payload: Json,
    debug_log: &SessionDebugLog,
) -> Option<Json> {
    let mut effects = EffectDispatcher::new(vec![], None);
    match scripted.runtime.dispatch(event, payload, &mut effects).await {
        Ok(value) => Some(value),
        Err(RuntimeError::Disabled) => None,
        Err(RuntimeError::Handler(message)) => {
            debug_log.record(
                crate::tools::tasks::current_timestamp(),
                DebugEventKind::Error {
                    operation: "extension_hook".to_owned(),
                    context: Some(format!("{extension_name}:{event}")),
                    message: message.clone(),
                },
            );
            eprintln!("[extension] {extension_name} {event} failed: {message}");
            None
        }
        Err(error) => {
            let message = error.to_string();
            debug_log.record(
                crate::tools::tasks::current_timestamp(),
                DebugEventKind::Error {
                    operation: "extension_hook".to_owned(),
                    context: Some(format!("{extension_name}:{event}")),
                    message: message.clone(),
                },
            );
            eprintln!("[extension] {extension_name} {event} failed: {message}");
            scripted.runtime.close().await;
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
