use serde_json::{Value as Json, json};
use tokio_util::sync::CancellationToken;

use crate::{
    extensions::{
        LoadedExtension, ScriptedExtension,
        capability::{HookKind, effect::EffectDispatcher},
        lua::RuntimeError,
    },
    session::turn_loop::engine::SessionEngine,
    session_debug_log::DebugEventKind,
    session_events::SessionEvent,
    tools::ToolResult,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::session::turn_loop) enum TurnEndStatus {
    Completed,
    Interrupted,
    Failed,
}

impl TurnEndStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Interrupted => "interrupted",
            Self::Failed => "failed",
        }
    }
}

pub(in crate::session::turn_loop) async fn session_start(engine: &SessionEngine) {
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
            extension,
            scripted,
            "session-start",
            payload,
            engine,
            &engine.interrupt_signal.token(),
        )
        .await;
    }
}

pub(in crate::session::turn_loop) async fn turn_start(engine: &SessionEngine, turn_index: usize) {
    if engine.child_prompt.is_some() {
        return;
    }
    engine.sandbox.begin_turn().await;
    for extension in &engine.extensions.extensions {
        let Some(scripted) = &extension.scripted else {
            continue;
        };
        if !scripted.hooks.contains(&HookKind::TurnStart) {
            continue;
        }
        let payload = turn_payload(engine, turn_index, None);
        dispatch(
            extension,
            scripted,
            "turn-start",
            payload,
            engine,
            &engine.interrupt_signal.token(),
        )
        .await;
    }
}

pub(in crate::session::turn_loop) async fn turn_end(
    engine: &SessionEngine,
    turn_index: usize,
    status: TurnEndStatus,
) {
    engine.debug_log.flush();
    if engine.child_prompt.is_some() {
        return;
    }
    engine.sandbox.end_turn().await;
    let cancel = CancellationToken::new();
    for extension in &engine.extensions.extensions {
        let Some(scripted) = &extension.scripted else {
            continue;
        };
        if !scripted.hooks.contains(&HookKind::TurnEnd) {
            continue;
        }
        let payload = turn_payload(engine, turn_index, Some(status));
        dispatch(extension, scripted, "turn-end", payload, engine, &cancel).await;
    }
}

pub(in crate::session::turn_loop) async fn before_tool_call(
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
            extension,
            scripted,
            "before-tool-call",
            payload,
            engine,
            &engine.interrupt_signal.token(),
        )
        .await
        {
            return Some(reason);
        }
    }
    None
}

pub(in crate::session::turn_loop) async fn after_tool_result(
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
            extension,
            scripted,
            "after-tool-result",
            payload,
            engine,
            &engine.interrupt_signal.token(),
        )
        .await;
    }
}

pub(in crate::session::turn_loop) async fn interrupted(engine: &SessionEngine) {
    let now = crate::tools::tasks::current_timestamp();
    engine.tasks.terminate_active_for_interrupt(now).await;
    engine.debug_log.flush();
    if engine.child_prompt.is_some() {
        return;
    }
    if let Some(children) = &engine.children {
        children.terminate_foreground(now).await;
    }
    let has_background_tasks = engine.tasks.has_running_background();
    let has_background_children = engine
        .children
        .as_ref()
        .is_some_and(|children| children.has_live_children());
    if !has_background_tasks && !has_background_children {
        engine.sandbox.stop().await;
    }
}

pub(in crate::session::turn_loop) async fn session_end(engine: &SessionEngine) {
    let now = crate::tools::tasks::current_timestamp();
    engine.tasks.shutdown(now).await;
    engine.debug_log.flush();
    if engine.child_prompt.is_some() {
        engine.database.checkpoint_wal_truncate().await;
        return;
    }
    if let Some(children) = &engine.children {
        children.terminate_all(now).await;
    }
    engine.sandbox.stop().await;
    if engine.owns_extensions
        && let Some(mcp_manager) = &engine.mcp_manager
    {
        mcp_manager.close_all().await;
    }
    let cancel = CancellationToken::new();
    for extension in &engine.extensions.extensions {
        let Some(scripted) = &extension.scripted else {
            continue;
        };
        if scripted.hooks.contains(&HookKind::SessionEnd) {
            let payload = json!({"session_id": engine.session_id});
            dispatch(extension, scripted, "session-end", payload, engine, &cancel).await;
        }
        if engine.owns_extensions {
            scripted.runtime.close().await;
        }
    }
    engine.database.checkpoint_wal_truncate().await;
}

async fn dispatch(
    extension: &LoadedExtension,
    scripted: &ScriptedExtension,
    event: &str,
    payload: Json,
    engine: &SessionEngine,
    cancel: &CancellationToken,
) -> Option<Json> {
    let extension_name = extension.name.as_str();
    let mut effects = EffectDispatcher::new_for_hook(
        extension.name.clone(),
        scripted.declared.clone(),
        extension.config_keys.clone(),
        engine.configuration.clone(),
        std::sync::Arc::clone(&engine.events),
    );
    match scripted
        .runtime
        .dispatch(event, payload, &mut effects, cancel)
        .await
    {
        Ok(value) => Some(value),
        Err(RuntimeError::Disabled | RuntimeError::Cancelled) => None,
        Err(RuntimeError::Handler(message)) => {
            engine.debug_log.record(
                crate::tools::tasks::current_timestamp(),
                DebugEventKind::Error {
                    operation: "extension_hook".to_owned(),
                    context: Some(format!("{extension_name}:{event}")),
                    message: message.clone(),
                },
            );
            engine.events.emit(SessionEvent::Diagnostic {
                source: format!("extension:{extension_name}"),
                message: format!("{event} failed: {message}"),
            });
            None
        }
        Err(error) => {
            let message = error.to_string();
            engine.debug_log.record(
                crate::tools::tasks::current_timestamp(),
                DebugEventKind::Error {
                    operation: "extension_hook".to_owned(),
                    context: Some(format!("{extension_name}:{event}")),
                    message: message.clone(),
                },
            );
            engine.events.emit(SessionEvent::Diagnostic {
                source: format!("extension:{extension_name}"),
                message: format!("{event} failed: {message}"),
            });
            if matches!(error, RuntimeError::Memory | RuntimeError::Crashed) {
                scripted.runtime.close().await;
            }
            None
        }
    }
}

fn turn_payload(engine: &SessionEngine, turn_index: usize, status: Option<TurnEndStatus>) -> Json {
    match status {
        Some(status) => json!({
            "session_id": engine.session_id,
            "turn_index": turn_index,
            "status": status.as_str(),
        }),
        None => json!({
            "session_id": engine.session_id,
            "turn_index": turn_index,
        }),
    }
}
