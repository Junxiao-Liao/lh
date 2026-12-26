use std::sync::{Arc, Mutex};

use mlua::{Lua, LuaOptions, StdLib, Table, Value, Variadic};
use rust_i18n::t;
use serde_json::{Value as Json, json};
use tokio::sync::{mpsc, oneshot};

use crate::{
    lua::{InstructionBudget, LuaError, bind_json, from_lua, to_lua},
    store::MAX_SAVED_OUTPUT_BYTES,
};

use super::{
    catalog::DEFAULT_SEARCH_LIMIT,
    error::McpError,
    manager::{McpCallContext, McpClientManager, McpToolSearch},
    strings::{LUA_ARGUMENTS_NOT_TABLE, LUA_FAILED_AFTER_OUTPUT, LUA_OUTPUT_LEFT_OUT, UNAVAILABLE},
};

const MEMORY_LIMIT: usize = 512 * 1024 * 1024;
const INSTRUCTION_BUDGET: u64 = 1_000_000_000;

#[derive(Clone, Default)]
struct PrintedOutput(Arc<Mutex<String>>);

impl PrintedOutput {
    fn add_line(&self, line: &str) {
        let mut text = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let limit = MAX_SAVED_OUTPUT_BYTES as usize;
        if text.len() >= limit {
            return;
        }
        text.push_str(line);
        text.push('\n');
        if text.len() > limit {
            let kept = text.floor_char_boundary(limit);
            text.truncate(kept);
            text.push('\n');
            text.push_str(&t!(LUA_OUTPUT_LEFT_OUT, limit = limit / (1024 * 1024)));
        }
    }

    fn take(&self) -> String {
        std::mem::take(
            &mut *self
                .0
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        )
    }
}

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
    max_sub_calls: usize,
    context: &McpCallContext<'_>,
) -> Result<String, String> {
    let printed = PrintedOutput::default();
    let returned = run_script(manager, script, max_sub_calls, &printed, context).await;
    let printed = printed.take();
    match returned {
        Ok(Json::Null) => Ok(printed),
        Ok(value) => Ok(printed + &text_of(&value)),
        Err(error) if printed.is_empty() => Err(error.to_string()),
        Err(error) => Err(t!(
            LUA_FAILED_AFTER_OUTPUT,
            error = error.to_string(),
            output = printed
        )
        .to_string()),
    }
}

async fn run_script(
    manager: &McpClientManager,
    script: &str,
    max_sub_calls: usize,
    printed: &PrintedOutput,
    context: &McpCallContext<'_>,
) -> Result<Json, McpError> {
    let budget = InstructionBudget::for_async_call(INSTRUCTION_BUDGET, context.cancel.clone());
    let lua = build_restricted_lua(&budget)?;
    let (tx, mut rx) = mpsc::unbounded_channel::<BridgeRequest>();
    bind_json(&lua).map_err(|error| McpError::LuaRuntime {
        detail: error.to_string(),
    })?;
    bind_mcp_global(&lua, tx)?;
    bind_print(&lua, printed.clone())?;

    let function = lua
        .load(script)
        .set_name("@mcp_run.lua")
        .into_function()
        .map_err(|error| classify_lua_error(&budget, error))?;
    let mut call_future = Box::pin(function.call_async::<Value>(()));
    let mut sub_call_count = 0usize;

    loop {
        tokio::select! {
            biased;
            _ = context.cancel.cancelled() => return Err(McpError::LuaCancelled),
            result = &mut call_future => {
                return match result {
                    Ok(value) => from_lua(value).map_err(|error| McpError::LuaRuntime {
                        detail: error.to_string(),
                    }),
                    Err(error) => Err(classify_lua_error(&budget, error)),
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
    }
}

fn build_restricted_lua(budget: &InstructionBudget) -> Result<Lua, McpError> {
    let lua = Lua::new_with(
        StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8,
        LuaOptions::new().catch_rust_panics(false),
    )
    .map_err(|error| McpError::LuaRuntime {
        detail: error.to_string(),
    })?;
    lua.set_memory_limit(MEMORY_LIMIT)
        .map_err(|error| McpError::LuaRuntime {
            detail: error.to_string(),
        })?;
    let globals = lua.globals();
    for forbidden in [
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

fn bind_print(lua: &Lua, printed: PrintedOutput) -> Result<(), McpError> {
    let print = lua
        .create_function(move |_, values: Variadic<Value>| {
            let texts = values
                .into_iter()
                .map(|value| from_lua(value).map(|value| text_of(&value)))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| mlua::Error::RuntimeError(error.to_string()))?;
            printed.add_line(&texts.join("\t"));
            Ok(())
        })
        .map_err(|error| runtime_err(&error))?;
    lua.globals()
        .raw_set("print", print)
        .map_err(|error| runtime_err(&error))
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
            Ok((
                field("tools")?,
                field("unavailable")?,
                field("more_matches")?,
            ))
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
                let arguments = from_lua(args.unwrap_or(Value::Nil))
                    .map(arguments_from_lua)
                    .map_err(|error| mlua::Error::RuntimeError(error.to_string()))?;
                if !arguments.is_object() {
                    return Err(mlua::Error::RuntimeError(
                        McpError::LuaInvalidArgs {
                            function: "call".to_owned(),
                            detail: t!(LUA_ARGUMENTS_NOT_TABLE).to_string(),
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

pub(super) fn arguments_from_lua(arguments: Json) -> Json {
    match arguments {
        Json::Null => json!({}),
        Json::Array(items) if items.is_empty() => json!({}),
        other => other,
    }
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

fn text_of(value: &Json) -> String {
    match value {
        Json::String(text) => text.clone(),
        other => other.to_string(),
    }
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
