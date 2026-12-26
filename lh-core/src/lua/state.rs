use mlua::{Lua, LuaOptions, StdLib, Value};

use super::{budget::InstructionBudget, error::LuaError};

pub(crate) const MEMORY_LIMIT: usize = 512 * 1024 * 1024;

pub(crate) fn sandboxed_state(budget: &InstructionBudget) -> Result<Lua, LuaError> {
    let lua = Lua::new_with(
        StdLib::COROUTINE | StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8,
        LuaOptions::new().catch_rust_panics(false),
    )?;
    lua.set_memory_limit(MEMORY_LIMIT)?;
    let globals = lua.globals();
    globals.raw_set("print", Value::Nil)?;
    globals.raw_set("dofile", Value::Nil)?;
    globals.raw_set("loadfile", Value::Nil)?;
    let math: mlua::Table = globals.raw_get("math")?;
    math.raw_set("random", Value::Nil)?;
    math.raw_set("randomseed", Value::Nil)?;
    budget.install(&lua)?;
    Ok(lua)
}
