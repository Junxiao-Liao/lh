use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use mlua::{Lua, LuaOptions, StdLib, Table, Value};
use rust_i18n::t;
use serde_json::{Value as Json, json};
use tokio::sync::{mpsc, oneshot};

use crate::lua::{InstructionBudget, LuaError, from_lua, to_lua};

use super::{
    catalog::DEFAULT_SEARCH_LIMIT,
    error::McpError,
    manager::{McpCallContext, McpClientManager, McpToolSearch},
    strings::{LUA_OUTPUT_TRUNCATED, UNAVAILABLE},
};

pub const MCP_LUA_MEMORY_LIMIT: usize = 4 * 1024 * 1024;
pub const MCP_LUA_INSTRUCTION_BUDGET: u64 = 2_000_000;
pub(super) const DEFAULT_TIMEOUT_MS: u64 = 30_000;
pub const MAX_TIMEOUT_MS: u64 = 120_000;
pub const MAX_OUTPUT_BYTES: usize = 64 * 1024;

enum BridgeCommand {
    Servers,
    Search {
        query: String,
        server: Option<String>,
        tool: Option<String>,
        names: Vec<String>,
        limit: usize,
        refresh: bool,
    },
    Call {
        server: String,
        tool: String,
        arguments: Json,
    },
}

struct BridgeRequest {
    command: BridgeCommand,
    response: oneshot::Sender<Result<Json, String>>,
}

pub(super) async fn run_mcp_lua(
    manager: &McpClientManager,
    script: &str,
    timeout_ms: u64,
    max_sub_calls: usize,
    context: &McpCallContext<'_>,
) -> Result<String, McpError> {
    let effective_timeout_ms = timeout_ms.clamp(100, MAX_TIMEOUT_MS);
    let interrupt = Arc::new(AtomicBool::new(false));
    let budget = InstructionBudget::new(MCP_LUA_INSTRUCTION_BUDGET, Arc::clone(&interrupt));
    let lua = build_restricted_lua(&budget)?;
    let (tx, mut rx) = mpsc::unbounded_channel::<BridgeRequest>();
    bind_json_global(&lua)?;
    bind_mcp_global(&lua, tx)?;

    let function = lua
        .load(script)
        .set_name("@mcp_run.lua")
        .into_function()
        .map_err(|error| classify_lua_error(&budget, error))?;
    let mut call_future = Box::pin(function.call_async::<Value>(()));
    let deadline = tokio::time::sleep(Duration::from_millis(effective_timeout_ms));
    tokio::pin!(deadline);
    let mut sub_call_count = 0usize;

    let raw_value = loop {
        tokio::select! {
            biased;
            _ = context.cancel.cancelled() => {
                interrupt.store(true, Ordering::Relaxed);
                return Err(McpError::LuaCancelled);
            }
            _ = &mut deadline => {
                interrupt.store(true, Ordering::Relaxed);
                return Err(McpError::LuaTimeout { ms: effective_timeout_ms });
            }
            result = &mut call_future => {
                break match result {
                    Ok(value) => from_lua(value).map_err(|error| McpError::LuaRuntime {
                        detail: error.to_string(),
                    })?,
                    Err(error) => return Err(classify_lua_error(&budget, error)),
                };
            }
            request = rx.recv() => {
                let Some(request) = request else {
                    return Err(McpError::LuaRuntime {
                        detail: t!(UNAVAILABLE).to_string(),
                    });
                };
                let outcome = Box::pin(handle_bridge_command(
                    manager,
                    request.command,
                    &mut sub_call_count,
                    max_sub_calls,
                    context,
                ))
                .await;
                let _ = request.response.send(outcome);
            }
        }
    };

    drop(call_future);
    drop(function);
    drop(lua);
    Ok(format_capped_output(&raw_value))
}

fn build_restricted_lua(budget: &InstructionBudget) -> Result<Lua, McpError> {
    let lua = Lua::new_with(
        StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8,
        LuaOptions::new().catch_rust_panics(false),
    )
    .map_err(|error| McpError::LuaRuntime {
        detail: error.to_string(),
    })?;
    lua.set_memory_limit(MCP_LUA_MEMORY_LIMIT)
        .map_err(|error| McpError::LuaRuntime {
            detail: error.to_string(),
        })?;
    let globals = lua.globals();
    for forbidden in [
        "print",
        "dofile",
        "loadfile",
        "load",
        "require",
        "coroutine",
        "io",
        "os",
        "package",
        "debug",
    ] {
        globals
            .raw_set(forbidden, Value::Nil)
            .map_err(|error| McpError::LuaRuntime {
                detail: error.to_string(),
            })?;
    }
    let table: Table = globals
        .raw_get("table")
        .map_err(|error| McpError::LuaRuntime {
            detail: error.to_string(),
        })?;
    let unpack: Value = table
        .raw_get("unpack")
        .map_err(|error| McpError::LuaRuntime {
            detail: error.to_string(),
        })?;
    globals
        .raw_set("unpack", unpack)
        .map_err(|error| McpError::LuaRuntime {
            detail: error.to_string(),
        })?;
    let math: Table = globals
        .raw_get("math")
        .map_err(|error| McpError::LuaRuntime {
            detail: error.to_string(),
        })?;
    let _ = math.raw_set("random", Value::Nil);
    let _ = math.raw_set("randomseed", Value::Nil);
    budget.install(&lua).map_err(|error| McpError::LuaRuntime {
        detail: error.to_string(),
    })?;
    Ok(lua)
}

fn bind_json_global(lua: &Lua) -> Result<(), McpError> {
    let json_table = lua.create_table().map_err(|error| runtime_err(&error))?;
    let encode = lua
        .create_function(|_, value: Value| {
            let parsed =
                from_lua(value).map_err(|error| mlua::Error::RuntimeError(error.to_string()))?;
            serde_json::to_string(&parsed)
                .map_err(|error| mlua::Error::RuntimeError(error.to_string()))
        })
        .map_err(|error| runtime_err(&error))?;
    let decode = lua
        .create_function(|lua, text: String| {
            let parsed: Json = serde_json::from_str(&text)
                .map_err(|error| mlua::Error::RuntimeError(error.to_string()))?;
            to_lua(lua, &parsed).map_err(|error| mlua::Error::RuntimeError(error.to_string()))
        })
        .map_err(|error| runtime_err(&error))?;
    json_table
        .raw_set("encode", encode)
        .map_err(|error| runtime_err(&error))?;
    json_table
        .raw_set("decode", decode)
        .map_err(|error| runtime_err(&error))?;
    lua.globals()
        .raw_set("json", json_table)
        .map_err(|error| runtime_err(&error))?;
    Ok(())
}

fn bind_mcp_global(
    lua: &Lua,
    sender: mpsc::UnboundedSender<BridgeRequest>,
) -> Result<(), McpError> {
    let mcp_table = lua.create_table().map_err(|error| runtime_err(&error))?;
    let servers_tx = sender.clone();
    let servers = lua
        .create_async_function(move |lua, ()| {
            let tx = servers_tx.clone();
            async move {
                let value = send_bridge(tx, BridgeCommand::Servers).await?;
                to_lua(&lua, &value).map_err(|error| mlua::Error::RuntimeError(error.to_string()))
            }
        })
        .map_err(|error| runtime_err(&error))?;
    let search = build_mcp_search_fn(lua, sender.clone())?;
    let call = build_mcp_call_fn(lua, sender)?;

    mcp_table
        .raw_set("servers", servers)
        .map_err(|error| runtime_err(&error))?;
    mcp_table
        .raw_set("search", search)
        .map_err(|error| runtime_err(&error))?;
    mcp_table
        .raw_set("call", call)
        .map_err(|error| runtime_err(&error))?;
    lua.globals()
        .raw_set("mcp", mcp_table)
        .map_err(|error| runtime_err(&error))?;
    Ok(())
}

fn build_mcp_search_fn(
    lua: &Lua,
    sender: mpsc::UnboundedSender<BridgeRequest>,
) -> Result<mlua::Function, McpError> {
    lua.create_async_function(move |lua, (query, opts): (String, Option<Value>)| {
        let tx = sender.clone();
        async move {
            let opts_json = match opts {
                Some(value) if !matches!(value, Value::Nil) => {
                    from_lua(value).map_err(|error| mlua::Error::RuntimeError(error.to_string()))?
                }
                _ => Json::Object(Default::default()),
            };
            let server = opts_json
                .get("server")
                .and_then(Json::as_str)
                .map(str::to_owned);
            let tool = opts_json
                .get("tool")
                .and_then(Json::as_str)
                .map(str::to_owned);
            let names: Vec<String> = opts_json
                .get("names")
                .and_then(Json::as_array)
                .map_or_default(|items| {
                    items
                        .iter()
                        .filter_map(Json::as_str)
                        .map(str::to_owned)
                        .collect()
                });
            let limit = opts_json
                .get("limit")
                .and_then(Json::as_u64)
                .map_or(DEFAULT_SEARCH_LIMIT, |n| n as usize);
            let refresh = opts_json
                .get("refresh")
                .and_then(Json::as_bool)
                .unwrap_or(false);
            let value = send_bridge(
                tx,
                BridgeCommand::Search {
                    query,
                    server,
                    tool,
                    names,
                    limit,
                    refresh,
                },
            )
            .await?;
            let field = |name: &str| {
                to_lua(&lua, value.get(name).unwrap_or(&Json::Null))
                    .map_err(|error| mlua::Error::RuntimeError(error.to_string()))
            };
            Ok((field("tools")?, field("unavailable")?))
        }
    })
    .map_err(|error| runtime_err(&error))
}

fn build_mcp_call_fn(
    lua: &Lua,
    sender: mpsc::UnboundedSender<BridgeRequest>,
) -> Result<mlua::Function, McpError> {
    lua.create_async_function(
        move |lua, (server, tool, args): (String, String, Option<Value>)| {
            let tx = sender.clone();
            async move {
                let arguments = match args {
                    Some(value) if !matches!(value, Value::Nil) => from_lua(value)
                        .map_err(|error| mlua::Error::RuntimeError(error.to_string()))?,
                    _ => json!({}),
                };
                if !arguments.is_object() {
                    return Err(mlua::Error::RuntimeError(
                        McpError::LuaInvalidArgs {
                            function: "call".to_owned(),
                            detail: "arguments must be a table/object".to_owned(),
                        }
                        .to_string(),
                    ));
                }
                let value = send_bridge(
                    tx,
                    BridgeCommand::Call {
                        server,
                        tool,
                        arguments,
                    },
                )
                .await?;
                to_lua(&lua, &value).map_err(|error| mlua::Error::RuntimeError(error.to_string()))
            }
        },
    )
    .map_err(|error| runtime_err(&error))
}

async fn send_bridge(
    tx: mpsc::UnboundedSender<BridgeRequest>,
    command: BridgeCommand,
) -> mlua::Result<Json> {
    let (response_tx, response_rx) = oneshot::channel();
    tx.send(BridgeRequest {
        command,
        response: response_tx,
    })
    .map_err(|_| mlua::Error::RuntimeError(t!(UNAVAILABLE).to_string()))?;
    let outcome = response_rx
        .await
        .map_err(|_| mlua::Error::RuntimeError(t!(UNAVAILABLE).to_string()))?;
    outcome.map_err(mlua::Error::RuntimeError)
}

async fn handle_bridge_command(
    manager: &McpClientManager,
    command: BridgeCommand,
    sub_call_count: &mut usize,
    max_sub_calls: usize,
    context: &McpCallContext<'_>,
) -> Result<Json, String> {
    match command {
        BridgeCommand::Servers => {
            let summaries = manager
                .server_summaries()
                .await
                .map_err(|error| error.to_string())?;
            serde_json::to_value(summaries).map_err(|error| error.to_string())
        }
        BridgeCommand::Search {
            query,
            server,
            tool,
            names,
            limit,
            refresh,
        } => {
            let results = Box::pin(manager.search_tools(
                &McpToolSearch {
                    query: &query,
                    server_filter: server.as_deref(),
                    exact_tool: tool.as_deref(),
                    exact_names: &names,
                    limit,
                    refresh,
                },
                context,
            ))
            .await
            .map_err(|error| error.to_string())?;
            serde_json::to_value(results).map_err(|error| error.to_string())
        }
        BridgeCommand::Call {
            server,
            tool,
            arguments,
        } => {
            if *sub_call_count >= max_sub_calls {
                return Err(McpError::LuaCallLimit {
                    limit: max_sub_calls,
                }
                .to_string());
            }
            *sub_call_count += 1;
            let outcome = Box::pin(manager.call_tool(&server, &tool, arguments, context))
                .await
                .map_err(|error| error.to_string())?;
            Ok(json!({
                "text": outcome.text,
                "content": outcome.content,
                "is_error": outcome.is_error,
            }))
        }
    }
}

fn format_capped_output(value: &Json) -> String {
    let text = match value {
        Json::Null => String::new(),
        Json::String(text) => text.clone(),
        other => other.to_string(),
    };
    if text.len() <= MAX_OUTPUT_BYTES {
        return text;
    }
    let mut cut = MAX_OUTPUT_BYTES;
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let notice = t!(LUA_OUTPUT_TRUNCATED, limit = MAX_OUTPUT_BYTES.to_string()).to_string();
    format!("{}\n\n[{notice}]", text.get(..cut).unwrap_or(""))
}

fn classify_lua_error(budget: &InstructionBudget, error: mlua::Error) -> McpError {
    if let Some(failure) = budget.failure() {
        return match failure {
            LuaError::Budget => McpError::LuaBudget,
            LuaError::Cancelled => McpError::LuaCancelled,
            LuaError::Memory => McpError::LuaMemory,
            LuaError::Runtime(detail) => McpError::LuaRuntime { detail },
        };
    }
    match error {
        mlua::Error::CallbackError { cause, .. } => classify_lua_error(budget, (*cause).clone()),
        mlua::Error::MemoryError(_) => McpError::LuaMemory,
        mlua::Error::RuntimeError(detail) => McpError::LuaRuntime { detail },
        mlua::Error::SyntaxError { message, .. } => McpError::LuaRuntime { detail: message },
        other => McpError::LuaRuntime {
            detail: other.to_string(),
        },
    }
}

fn runtime_err(error: &mlua::Error) -> McpError {
    McpError::LuaRuntime {
        detail: error.to_string(),
    }
}
