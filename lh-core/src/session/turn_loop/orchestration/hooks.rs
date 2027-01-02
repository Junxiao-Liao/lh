use std::path::Path;

use serde_json::{Value as Json, json};
use tokio_util::sync::CancellationToken;

use crate::{
    diagnostics::ErrorRecord,
    extensions::{
        LoadedExtension, ScriptedExtension,
        capability::{HookKind, effect::EffectDispatcher},
        lua::RuntimeError,
    },
    session::turn_loop::{
        engine::SessionEngine,
        goal::{self, PauseReason},
    },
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
    if engine.child_prompt.is_some() {
        return;
    }
    if let Some(children) = &engine.children {
        children.terminate_foreground(now).await;
    }
    goal::pause_with_notice(engine, PauseReason::Interrupted, now).await;
}

pub(in crate::session::turn_loop) async fn session_end(engine: &SessionEngine) {
    let now = crate::tools::tasks::current_timestamp();
    engine.tasks.shutdown(now).await;
    if engine.child_prompt.is_some() {
        engine.database.checkpoint_wal_truncate().await;
        return;
    }
    if let Some(children) = &engine.children {
        children.terminate_all(now).await;
    }
    goal::pause_with_notice(engine, PauseReason::Interrupted, now).await;
    engine.sandbox.stop().await;
    if engine.owns_mcp_manager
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
        Err(RuntimeError::Cancelled) => None,
        Err(error) => {
            let (message, loggable_message) = match error {
                RuntimeError::Handler(message) => {
                    let place = place_in_handler(&message).unwrap_or_default();
                    let loggable = format!("handler failed {place}");
                    (message, loggable)
                }
                other => (other.to_string(), other.to_string()),
            };
            ErrorRecord::new("extension", "hook", loggable_message.trim_end())
                .in_session(&engine.session_id)
                .with_detail("extension", extension_name)
                .with_detail("hook", event)
                .send();
            engine.events.emit(SessionEvent::Diagnostic {
                source: format!("extension:{extension_name}"),
                message: format!("{event} failed: {message}"),
            });
            None
        }
    }
}

fn place_in_handler(message: &str) -> Option<&str> {
    let (place, _) = message.split_once(": ")?;
    let file_and_line = Path::new(place).file_name()?.to_str()?;
    let (_, line) = file_and_line.rsplit_once(':')?;
    line.parse::<u32>().is_ok().then_some(file_and_line)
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
